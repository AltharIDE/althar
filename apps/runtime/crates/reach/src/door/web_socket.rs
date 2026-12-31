//! A device's connection to the API over a WebSocket (`webSocketPort`, packages/transport-node/src/https/webSocket.ts): its
//! binary messages are one stream of bytes, and the API's frames go in that, each after its length, wherever a message ends.
//! A device that answers no ping for half a minute is let go of, so one half gone holds no place for ever.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use althar_kit::clock::SharedClock;
use althar_protocol::frames::{Incoming, MAX_FRAME, Outgoing};
use bytes::{Buf, Bytes, BytesMut};
use futures_util::future::BoxFuture;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use hyper::upgrade::Upgraded;
use hyper_util::rt::TokioIo;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

const LENGTH: usize = 4;
/// What may wait to be written before a device is taken to have stopped reading.
const MAX_WRITE_BUFFER: usize = 128 * 1024 * 1024;
const PINGS_EVERY: Duration = Duration::from_secs(30);

type Socket = WebSocketStream<TokioIo<Upgraded>>;

enum Out {
    Frame(Bytes),
    Ping,
    /// Nothing more goes: said, and told once it is.
    Close(oneshot::Sender<()>),
}

/// The way a connection's frames go to its device.
pub struct SocketOut {
    queue: mpsc::UnboundedSender<Out>,
    waiting: Arc<AtomicUsize>,
}

/// A connection's frames as they come from its device.
pub struct SocketIn {
    socket: SplitStream<Socket>,
    held: BytesMut,
    alive: Arc<AtomicBool>,
}

impl Outgoing for SocketOut {
    async fn send(&mut self, body: Vec<u8>) -> io::Result<()> {
        let length = u32::try_from(body.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        let size = body.len() + LENGTH;
        if self.waiting.fetch_add(size, Ordering::AcqRel) + size > MAX_WRITE_BUFFER {
            return Err(io::Error::other("the device has stopped reading"));
        }
        let mut frame = Vec::with_capacity(size);
        frame.extend_from_slice(&length.to_be_bytes());
        frame.extend_from_slice(&body);
        let sent = self.queue.send(Out::Frame(frame.into()));
        sent.map_err(|_| io::ErrorKind::BrokenPipe.into())
    }

    async fn close(&mut self) {
        let (tell, told) = oneshot::channel();
        if self.queue.send(Out::Close(tell)).is_ok() {
            // Gone, where it was cut meanwhile.
            let _ = told.await;
        }
    }
}

impl Incoming for SocketIn {
    async fn next(&mut self) -> io::Result<Option<Vec<u8>>> {
        let broken = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why.to_owned());
        loop {
            if let Some(length) = self.held.first_chunk::<LENGTH>() {
                let length = u32::from_be_bytes(*length) as usize;
                if length == 0 || length > MAX_FRAME {
                    return Err(broken("a frame of a length the API has none of"));
                }
                if self.held.len() >= length + LENGTH {
                    self.held.advance(LENGTH);
                    return Ok(Some(self.held.split_to(length).to_vec()));
                }
                self.held.reserve(length + LENGTH - self.held.len());
            }
            match self.socket.next().await {
                Some(Ok(Message::Binary(piece))) => self.held.extend_from_slice(&piece),
                Some(Ok(Message::Pong(_))) => self.alive.store(true, Ordering::Release),
                // Answered by the socket itself.
                Some(Ok(Message::Ping(_) | Message::Frame(_))) => {}
                Some(Ok(Message::Text(_))) => return Err(broken("a message that isn't binary")),
                Some(Ok(Message::Close(_))) | None => return Ok(None),
                Some(Err(error)) => return Err(io::Error::other(error)),
            }
        }
    }
}

/// Serves a device's connection until it closes or goes: `first` sent before anything, then what `serve` says.
pub async fn carry(
    upgraded: Upgraded,
    clock: SharedClock,
    first: Vec<u8>,
    serve: impl FnOnce(SocketIn, SocketOut) -> BoxFuture<'static, ()>,
) {
    let most = Some(MAX_FRAME + LENGTH);
    let config = WebSocketConfig::default()
        .max_message_size(most)
        .max_frame_size(most);
    let socket = TokioIo::new(upgraded);
    let socket = WebSocketStream::from_raw_socket(socket, Role::Server, Some(config)).await;
    let (sink, stream) = socket.split();
    let (queue, queued) = mpsc::unbounded_channel();
    let (waiting, alive) = (
        Arc::<AtomicUsize>::default(),
        Arc::new(AtomicBool::new(true)),
    );
    let mut outgoing = SocketOut {
        queue: queue.clone(),
        waiting: waiting.clone(),
    };
    let incoming = SocketIn {
        socket: stream,
        held: BytesMut::new(),
        alive: alive.clone(),
    };
    if outgoing.send(first).await.is_err() {
        return;
    }
    let beating = async {
        loop {
            clock.sleep(PINGS_EVERY).await;
            if !alive.swap(false, Ordering::AcqRel) || queue.send(Out::Ping).is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = serve(incoming, outgoing) => {}
        () = write_all(sink, queued, &waiting) => {}
        () = beating => {}
    }
}

/// Writes what is queued, as it comes, until nothing more goes or the device is gone.
async fn write_all(
    mut sink: SplitSink<Socket, Message>,
    mut queued: mpsc::UnboundedReceiver<Out>,
    waiting: &AtomicUsize,
) {
    while let Some(out) = queued.recv().await {
        let (written, size) = match out {
            Out::Frame(frame) => {
                let size = frame.len();
                (sink.send(Message::Binary(frame)).await, size)
            }
            Out::Ping => (sink.send(Message::Ping(Bytes::new())).await, 0),
            Out::Close(tell) => {
                // Said where it can be; it goes either way.
                let _ = sink.close().await;
                let _ = tell.send(());
                // What serves it ends now, and this with it.
                return std::future::pending().await;
            }
        };
        waiting.fetch_sub(size, Ordering::AcqRel);
        if written.is_err() {
            return;
        }
    }
}
