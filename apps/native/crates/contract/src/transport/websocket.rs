//! A paired workspace's WebSocket (`@althar/transport-node`'s `https/webSocket.ts`, as the `ws` package speaks it): the
//! upgrade to `wss://<origin>/v1/api` with the device's proof, then binary messages only, no compression, whose bytes
//! are one byte stream carrying the same length-prefixed frames as the profile's private socket. A text message ends it.
//!
//! The socket is pumped on a thread of its own ([`pump`]) into an in-memory pipe ([`duplex`]) whose other end the
//! contract's [`Connection`](super::Connection) reads and writes as any stream: what the pipe is given goes as a binary
//! message, each message's bytes come out of it, a ping is answered with its pong, and a ping goes every 30 seconds,
//! the socket dropped where the last one went unanswered (`webSocketHeartbeat`), so a half-open peer can't hold it.

use std::collections::VecDeque;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_lite::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, FutureExt as _};
use ring::rand::{SecureRandom, SystemRandom};

use super::frames::MAX_FRAME;
use crate::ApiError;

/// How often a ping goes, and how long its pong has.
pub const HEARTBEAT: Duration = Duration::from_secs(30);
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// The most a message may carry: a frame of the stream and its length.
const MAX_MESSAGE: usize = MAX_FRAME + 4;

fn refused() -> Box<ApiError> {
    ApiError::new(
        "AuthenticationFailed",
        "The workspace refused this device connection. Check its certificate or pair the device again.",
    )
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .expect("the system's randomness");
    bytes
}

/// The upgrade: what follows the answer's head, already read, where the workspace took it.
pub async fn upgrade<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    host: &str,
    path: &str,
    authorization: &str,
) -> Result<Vec<u8>, Box<ApiError>> {
    let key = STANDARD.encode(random::<16>());
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nAuthorization: {authorization}\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|_| refused())?;
    stream.flush().await.map_err(|_| refused())?;
    let mut read = Vec::new();
    let mut chunk = [0; 4096];
    let end = loop {
        if let Some(at) = read.windows(4).position(|four| four == b"\r\n\r\n") {
            break at + 4;
        }
        if read.len() > 16 * 1024 {
            return Err(refused());
        }
        let count = stream.read(&mut chunk).await.map_err(|_| refused())?;
        if count == 0 {
            return Err(refused());
        }
        read.extend_from_slice(&chunk[..count]);
    };
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut response = httparse::Response::new(&mut headers);
    response.parse(&read[..end]).map_err(|_| refused())?;
    let accept = response
        .headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case("sec-websocket-accept"))
        .map(|header| header.value.to_vec());
    let expected = STANDARD.encode(
        ring::digest::digest(
            &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
            format!("{key}{GUID}").as_bytes(),
        )
        .as_ref(),
    );
    if response.code != Some(101) || accept.as_deref() != Some(expected.as_bytes()) {
        return Err(refused());
    }
    Ok(read[end..].to_vec())
}

/// A message's kind, by its opcode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opcode {
    Continuation,
    Text,
    Binary,
    Close,
    Ping,
    Pong,
}

impl Opcode {
    fn of(code: u8) -> Option<Opcode> {
        Some(match code {
            0 => Opcode::Continuation,
            1 => Opcode::Text,
            2 => Opcode::Binary,
            8 => Opcode::Close,
            9 => Opcode::Ping,
            10 => Opcode::Pong,
            _ => return None,
        })
    }

    fn code(self) -> u8 {
        match self {
            Opcode::Continuation => 0,
            Opcode::Text => 1,
            Opcode::Binary => 2,
            Opcode::Close => 8,
            Opcode::Ping => 9,
            Opcode::Pong => 10,
        }
    }
}

/// A frame as a client sends it: whole, masked.
pub fn client_frame(opcode: Opcode, payload: &[u8]) -> Vec<u8> {
    let mut frame = vec![0x80 | opcode.code()];
    match payload.len() {
        length @ 0..=125 => frame.push(0x80 | length as u8),
        length @ 126..=65_535 => {
            frame.push(0x80 | 126);
            frame.extend((length as u16).to_be_bytes());
        }
        length => {
            frame.push(0x80 | 127);
            frame.extend((length as u64).to_be_bytes());
        }
    }
    let mask = random::<4>();
    frame.extend(mask);
    frame.extend(
        payload
            .iter()
            .enumerate()
            .map(|(at, byte)| byte ^ mask[at % 4]),
    );
    frame
}

/// A frame no server may send: masked, too big, or of an opcode unknown.
#[derive(Debug, PartialEq, Eq)]
pub struct Refused;

/// The next frame a server sent, from what was read so far: its opcode and payload, and how many bytes it took; none
/// where it isn't whole yet. A masked one, one too big or one of an opcode unknown is refused.
pub fn server_frame(read: &[u8]) -> Result<Option<(Opcode, Vec<u8>, usize)>, Refused> {
    let [first, second, ..] = read else {
        return Ok(None);
    };
    let opcode = Opcode::of(first & 0x0f).ok_or(Refused)?;
    if second & 0x80 != 0 || first & 0x70 != 0 {
        return Err(Refused);
    }
    let (length, at) = match second & 0x7f {
        126 => match read.get(2..4) {
            Some(bytes) => (u16::from_be_bytes([bytes[0], bytes[1]]) as usize, 4),
            None => return Ok(None),
        },
        127 => match read.get(2..10) {
            Some(bytes) => (
                u64::from_be_bytes(bytes.try_into().map_err(|_| Refused)?) as usize,
                10,
            ),
            None => return Ok(None),
        },
        length => (length as usize, 2),
    };
    if length > MAX_MESSAGE {
        return Err(Refused);
    }
    match read.get(at..at + length) {
        Some(payload) => Ok(Some((opcode, payload.to_vec(), at + length))),
        None => Ok(None),
    }
}

/// One direction of the pipe: bytes waiting, whether its writer is gone, and its reader waiting.
#[derive(Default)]
struct Way {
    bytes: VecDeque<u8>,
    closed: bool,
    waiting: Option<Waker>,
}

impl Way {
    fn wake(&mut self) {
        if let Some(waker) = self.waiting.take() {
            waker.wake();
        }
    }
}

/// One end of an in-memory pipe: what it writes the other reads. Its clones are the same end, so its reading half and
/// its writing half can go to different owners; the last clone dropped closes both ways.
#[derive(Clone)]
pub struct End {
    reads: Arc<Mutex<Way>>,
    writes: Arc<Mutex<Way>>,
    _alive: Arc<Alive>,
}

/// Closes both ways as the last clone of an end goes.
struct Alive {
    reads: Arc<Mutex<Way>>,
    writes: Arc<Mutex<Way>>,
}

impl Drop for Alive {
    fn drop(&mut self) {
        for way in [&self.reads, &self.writes] {
            let mut way = way.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            way.closed = true;
            way.wake();
        }
    }
}

/// A pipe's two ends.
pub fn duplex() -> (End, End) {
    let one = Arc::new(Mutex::new(Way::default()));
    let other = Arc::new(Mutex::new(Way::default()));
    let end = |reads: &Arc<Mutex<Way>>, writes: &Arc<Mutex<Way>>| End {
        reads: reads.clone(),
        writes: writes.clone(),
        _alive: Arc::new(Alive {
            reads: reads.clone(),
            writes: writes.clone(),
        }),
    };
    (end(&one, &other), end(&other, &one))
}

impl AsyncRead for End {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        let mut way = self
            .reads
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if way.bytes.is_empty() {
            if way.closed {
                return Poll::Ready(Ok(0));
            }
            way.waiting = Some(context.waker().clone());
            return Poll::Pending;
        }
        let count = into.len().min(way.bytes.len());
        for (slot, byte) in into.iter_mut().zip(way.bytes.drain(..count)) {
            *slot = byte;
        }
        Poll::Ready(Ok(count))
    }
}

impl AsyncWrite for End {
    fn poll_write(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let mut way = self
            .writes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if way.closed {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        }
        way.bytes.extend(bytes);
        way.wake();
        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_close(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let mut way = self
            .writes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        way.closed = true;
        way.wake();
        Poll::Ready(Ok(()))
    }
}

/// What woke the pump.
enum Woke {
    Socket(io::Result<usize>),
    Pipe(io::Result<usize>),
    Beat,
}

/// Pumps a socket into a pipe's end and back, until either ends: `read` is what the upgrade read past its answer.
pub async fn pump<S: AsyncRead + AsyncWrite + Unpin>(socket: S, read: Vec<u8>, end: End) {
    pump_at(HEARTBEAT, socket, read, end).await;
}

/// Sends a frame, unless the socket takes no more of it for a whole beat: the network went with more waiting to be sent than
/// the system holds, where no ping gets out to find that nobody answers.
async fn sends<S: AsyncWrite + Unpin>(
    socket: &mut S,
    opcode: Opcode,
    payload: &[u8],
    beat: Duration,
) -> bool {
    let frame = client_frame(opcode, payload);
    async { socket.write_all(&frame).await.is_ok() && socket.flush().await.is_ok() }
        .or(async {
            async_io::Timer::after(beat).await;
            false
        })
        .await
}

async fn pump_at<S: AsyncRead + AsyncWrite + Unpin>(
    every: Duration,
    mut socket: S,
    read: Vec<u8>,
    mut end: End,
) {
    let mut from_socket = read;
    let mut socket_chunk = vec![0; 64 * 1024];
    let mut pipe_chunk = vec![0; 64 * 1024];
    let mut answered = true;
    let mut beat = async_io::Timer::interval(every);
    loop {
        // Whole frames first: what was read may hold several.
        loop {
            match server_frame(&from_socket) {
                Ok(Some((opcode, payload, taken))) => {
                    from_socket.drain(..taken);
                    match opcode {
                        Opcode::Binary | Opcode::Continuation => {
                            if end.write_all(&payload).await.is_err() {
                                return;
                            }
                        }
                        Opcode::Ping => {
                            if !sends(&mut socket, Opcode::Pong, &payload, every).await {
                                return;
                            }
                        }
                        Opcode::Pong => answered = true,
                        Opcode::Close | Opcode::Text => {
                            sends(&mut socket, Opcode::Close, &[], every).await;
                            return;
                        }
                    }
                }
                Ok(None) => break,
                Err(Refused) => return,
            }
        }
        let woke = async { Woke::Socket(socket.read(&mut socket_chunk).await) }
            .or(async { Woke::Pipe(end.read(&mut pipe_chunk).await) })
            .or(async {
                use futures_lite::StreamExt as _;
                beat.next().await;
                Woke::Beat
            })
            .await;
        match woke {
            Woke::Socket(Ok(count)) if count > 0 => {
                from_socket.extend_from_slice(&socket_chunk[..count])
            }
            Woke::Pipe(Ok(count)) if count > 0 => {
                if !sends(&mut socket, Opcode::Binary, &pipe_chunk[..count], every).await {
                    return;
                }
            }
            Woke::Beat => {
                if !answered {
                    return;
                }
                answered = false;
                if !sends(&mut socket, Opcode::Ping, &[], every).await {
                    return;
                }
            }
            // Either end closed, or failed.
            Woke::Pipe(Err(_)) | Woke::Pipe(Ok(_)) => {
                sends(&mut socket, Opcode::Close, &[], every).await;
                return;
            }
            Woke::Socket(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server's frame, unmasked.
    fn from_server(opcode: Opcode, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![0x80 | opcode.code()];
        if payload.len() < 126 {
            frame.push(payload.len() as u8);
        } else {
            frame.push(126);
            frame.extend((payload.len() as u16).to_be_bytes());
        }
        frame.extend(payload);
        frame
    }

    /// A client's frame, unmasked again.
    fn unmasked(frame: &[u8]) -> (u8, Vec<u8>) {
        let (length, at) = match frame[1] & 0x7f {
            126 => (u16::from_be_bytes([frame[2], frame[3]]) as usize, 4),
            length => (length as usize, 2),
        };
        assert!(frame[1] & 0x80 != 0, "a client masks what it sends");
        let mask = &frame[at..at + 4];
        let payload = frame[at + 4..at + 4 + length]
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index % 4])
            .collect();
        (frame[0] & 0x0f, payload)
    }

    #[test]
    fn reads_a_servers_frames_as_they_come_whole_and_refuses_a_masked_one() {
        let mut read = from_server(Opcode::Binary, b"hello");
        read.extend(from_server(Opcode::Ping, b""));
        let (opcode, payload, taken) = server_frame(&read).unwrap().unwrap();
        assert_eq!(
            (opcode, payload.as_slice()),
            (Opcode::Binary, &b"hello"[..])
        );
        assert_eq!(
            server_frame(&read[taken..]).unwrap().unwrap().0,
            Opcode::Ping
        );
        assert_eq!(server_frame(&read[..3]).unwrap(), None);
        let long = from_server(Opcode::Binary, &[7; 300]);
        assert_eq!(server_frame(&long).unwrap().unwrap().1.len(), 300);
        assert!(server_frame(&client_frame(Opcode::Binary, b"x")).is_err());
    }

    #[test]
    fn masks_what_it_sends_and_says_its_length() {
        for size in [0, 5, 125, 126, 70_000] {
            let payload = vec![3; size];
            let frame = client_frame(Opcode::Binary, &payload);
            if size < 65_536 {
                assert_eq!(unmasked(&frame), (2, payload));
            } else {
                assert_eq!(frame[1] & 0x7f, 127);
            }
        }
    }

    #[test]
    fn pumps_messages_into_the_pipe_and_back_answering_a_ping_and_ending_with_either_end() {
        futures_lite::future::block_on(async {
            let (socket, mut server) = duplex();
            let (here, mut connection) = duplex();
            let pumping = std::thread::spawn(move || {
                futures_lite::future::block_on(pump(
                    socket,
                    from_server(Opcode::Binary, b"early"),
                    here,
                ));
            });
            let mut read = [0; 5];
            connection.read_exact(&mut read).await.unwrap();
            assert_eq!(&read, b"early");
            server
                .write_all(&from_server(Opcode::Ping, b"beat"))
                .await
                .unwrap();
            connection.write_all(b"from the client").await.unwrap();
            let mut said = Vec::new();
            let mut chunk = [0; 256];
            // A pong and a binary message, in whichever order the pump woke to them.
            while said.len() < 2 + 4 + 4 + 2 + 4 + 15 {
                let count = server.read(&mut chunk).await.unwrap();
                said.extend_from_slice(&chunk[..count]);
            }
            let first = unmasked(&said);
            let first_length = 2 + 4 + first.1.len();
            let second = unmasked(&said[first_length..]);
            let mut got = vec![first, second];
            got.sort();
            assert_eq!(
                got,
                vec![(2, b"from the client".to_vec()), (10, b"beat".to_vec())]
            );
            server
                .write_all(&from_server(Opcode::Close, b""))
                .await
                .unwrap();
            pumping.join().unwrap();
            assert_eq!(
                connection.read(&mut chunk).await.unwrap(),
                0,
                "the pipe ends with the socket"
            );
        });
    }

    /// A socket whose network went: nothing comes, and it takes nothing more.
    struct Gone;

    impl AsyncRead for Gone {
        fn poll_read(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
            _: &mut [u8],
        ) -> Poll<io::Result<usize>> {
            Poll::Pending
        }
    }

    impl AsyncWrite for Gone {
        fn poll_write(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
            _: &[u8],
        ) -> Poll<io::Result<usize>> {
            Poll::Pending
        }

        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Pending
        }

        fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Pending
        }
    }

    #[test]
    fn ends_where_the_network_went_in_the_middle_of_a_send() {
        futures_lite::future::block_on(async {
            let (here, mut connection) = duplex();
            connection.write_all(b"from the client").await.unwrap();
            pump_at(Duration::from_millis(20), Gone, Vec::new(), here).await;
            let read = connection.read(&mut [0; 8]).await.unwrap();
            assert_eq!(read, 0, "the pipe ends with it");
        });
    }
}
