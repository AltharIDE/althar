//! Every connection between the native app and the runtime, over the one pipe the app starts the runtime with, as the
//! TypeScript runtime keeps them (apps/desktop/src/runtime/parent/channels.ts and pipeParent.ts): the control messages,
//! and each window's connection to the API. Each frame says whose it is: four bytes of the connection's number, four of
//! the body's length, both big-endian, then the body, the contract's wire JSON. Connection 0 is the control channel; the
//! app numbers each other as it opens it (`open-window`, with its number `c` and `role: 'internal'` for its own), and
//! either end closes one with `close-window`.
//!
//! What the app says of its connections is read here, as it arrives, so the frames that follow an `open-window` find
//! their connection; the rest of what it says goes to the runtime, held until it takes it. Anything out of step on the
//! pipe itself, or on the control channel, ends every connection: the runtime takes that as the app gone.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use althar_wire::wire;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::frames::{Incoming, MAX_FRAME, Outgoing};

/// The control channel's number.
pub const CONTROL: u32 = 0;
/// Connections the app may have open at once: its windows, its own, the edge's, with room to spare.
pub const MOST_CONNECTIONS: usize = 64;
const HEADER: usize = 8;
/// Messages a connection holds until the runtime serves it.
const MOST_HELD: usize = 32;
/// What may wait to be written before the app is taken to have stopped reading.
const MAX_WRITE_BUFFER: usize = 128 * 1024 * 1024;
/// How much is read from the pipe at once: many small frames in one read, as most are.
const READ_AT_ONCE: usize = 64 * 1024;

/// Whose a connection is, as the app said when it opened it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// One of the person's windows.
    Window,
    /// The app's own.
    Internal,
}

/// Whom a harness has a connection served as, beside the person's window (`OpenedAs`,
/// packages/contracts/src/testing/control.ts).
#[cfg(feature = "testing")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenedAs {
    /// Another of the person's devices.
    Device,
    /// Another person's window.
    Actor,
}

/// A connection the app opened, to be served.
pub struct Client {
    pub role: Role,
    /// Whom it is served as instead, where a harness opened it.
    #[cfg(feature = "testing")]
    pub opened_as: Option<OpenedAs>,
    pub incoming: PortIn,
    pub outgoing: PortOut,
}

/// The runtime's end of the pipe: what the app says and the connections it opens, each held until it is taken.
pub struct Pipe {
    /// What the app says on the control channel, but for its connections. It ends as the pipe does.
    pub said: mpsc::UnboundedReceiver<Value>,
    /// The connections it opens. It ends as the pipe does.
    pub clients: mpsc::UnboundedReceiver<Client>,
    pub control: Control,
}

/// The way to say something to the app.
#[derive(Clone)]
pub struct Control(Arc<Shared>);

/// What a connection's frames wait in, and whether the runtime serves it yet.
struct Port {
    frames: mpsc::UnboundedSender<Vec<u8>>,
    served: Arc<AtomicBool>,
    held: usize,
    held_bytes: usize,
}

struct Shared {
    ports: Mutex<HashMap<u32, Port>>,
    out: mpsc::UnboundedSender<(u32, Vec<u8>)>,
    waiting: AtomicUsize,
    ended: CancellationToken,
}

impl Shared {
    fn ports(&self) -> MutexGuard<'_, HashMap<u32, Port>> {
        // Each change of the map is one call, so a panic while it was held left it whole.
        self.ports
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn end(&self) {
        self.ended.cancel();
        self.ports().clear();
    }

    /// Queues a frame: too many bytes waiting, and the app has stopped reading, which ends the pipe.
    fn write(&self, id: u32, body: Vec<u8>) {
        if self.ended.is_cancelled() {
            return;
        }
        let bytes = body.len() + HEADER;
        if self.waiting.fetch_add(bytes, Ordering::AcqRel) + bytes > MAX_WRITE_BUFFER {
            return self.end();
        }
        let _ = self.out.send((id, body));
    }

    fn post(&self, message: &Value) {
        match wire::encode_json(message) {
            Ok(body) if body.len() <= MAX_FRAME => self.write(CONTROL, body),
            // One the wire can't carry is left out, never the pipe.
            _ => eprintln!(
                "A message to the app couldn’t be framed: {}",
                message["type"].as_str().unwrap_or("undefined")
            ),
        }
    }

    /// Closes a connection from this side, said to the app; nothing where it is closed already.
    fn close(&self, id: u32) {
        if self.ports().remove(&id).is_some() {
            self.post(&json!({ "type": "close-window", "c": id }));
        }
    }

    /// Hands a frame to its connection; one that isn't open, as one that just closed, has none to hand it to.
    fn arrived(&self, id: u32, body: Vec<u8>) {
        let too_many = {
            let mut ports = self.ports();
            let Some(port) = ports.get_mut(&id) else {
                return;
            };
            let bytes = body.len();
            let _ = port.frames.send(body);
            if port.served.load(Ordering::Acquire) {
                return;
            }
            port.held += 1;
            port.held_bytes += bytes;
            port.held > MOST_HELD || port.held_bytes > MAX_FRAME
        };
        if too_many {
            self.close(id);
        }
    }
}

impl Control {
    /// Says something to the app. Once the pipe has ended, nothing.
    pub fn post(&self, message: &Value) {
        self.0.post(message);
    }

    /// Whether the pipe has ended.
    pub fn ended(&self) -> bool {
        self.0.ended.is_cancelled()
    }

    /// Over once the pipe has ended: the app gone, crashed or not.
    pub async fn gone(&self) {
        self.0.ended.cancelled().await;
    }

    /// Holds this thread until what was said so far has gone to the app, or the pipe has ended, no longer than `within`: for a
    /// panic, whose unwinding takes the pipe down. Others must be moving the pipe meanwhile.
    pub fn held_until_flushed(&self, within: std::time::Duration) {
        let began = std::time::Instant::now();
        while !self.ended()
            && self.0.waiting.load(Ordering::Acquire) > 0
            && began.elapsed() < within
        {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Over once what was said so far has gone to the app, or the pipe has ended.
    pub async fn flushed(&self) {
        while !self.ended() && self.0.waiting.load(Ordering::Acquire) > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
    }
}

/// A connection's frames as the app sends them.
pub struct PortIn {
    frames: mpsc::UnboundedReceiver<Vec<u8>>,
    served: Arc<AtomicBool>,
}

impl Incoming for PortIn {
    async fn next(&mut self) -> io::Result<Option<Vec<u8>>> {
        self.served.store(true, Ordering::Release);
        Ok(self.frames.recv().await)
    }
}

/// The way out to one of the app's connections. Let go of, it closes, as `close` does.
pub struct PortOut {
    id: u32,
    shared: Weak<Shared>,
}

impl PortOut {
    fn shut(&self) {
        if let Some(shared) = self.shared.upgrade() {
            shared.close(self.id);
        }
    }
}

impl Outgoing for PortOut {
    async fn send(&mut self, body: Vec<u8>) -> io::Result<()> {
        let shared = self.shared.upgrade().ok_or(io::ErrorKind::BrokenPipe)?;
        if !shared.ports().contains_key(&self.id) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        shared.write(self.id, body);
        Ok(())
    }

    async fn close(&mut self) {
        self.shut();
    }
}

impl Drop for PortOut {
    fn drop(&mut self) {
        self.shut();
    }
}

/// What the app said of a connection (`connectionSaid`).
enum Connection {
    Open(u32, Role),
    Close(u32),
}

impl Connection {
    fn said(message: &Value) -> Option<Connection> {
        let kind = message.get("type")?.as_str()?;
        let number = || {
            let c = message.get("c")?.as_f64()?;
            (c.fract() == 0.0 && (1.0..=f64::from(u32::MAX)).contains(&c)).then_some(c as u32)
        };
        match kind {
            "open-window" => {
                let role = match message.get("role").and_then(Value::as_str) {
                    Some("internal") => Role::Internal,
                    _ => Role::Window,
                };
                Some(Connection::Open(number()?, role))
            }
            "close-window" => Some(Connection::Close(number()?)),
            _ => None,
        }
    }
}

/// The pipe over a stream, and what moves its frames: the pipe lives while that future is polled, and has ended once it
/// is over.
pub fn pipe<R, W>(reader: R, writer: W) -> (Pipe, impl Future<Output = ()> + Send)
where
    R: AsyncRead + Unpin + Send,
    W: AsyncWrite + Unpin + Send,
{
    let (out, queue) = mpsc::unbounded_channel();
    let (say, said) = mpsc::unbounded_channel();
    let (hand, clients) = mpsc::unbounded_channel();
    let shared = Arc::new(Shared {
        ports: Mutex::new(HashMap::new()),
        out,
        waiting: AtomicUsize::new(0),
        ended: CancellationToken::new(),
    });
    let control = Control(shared.clone());
    let moving = async move {
        let ended = shared.ended.clone();
        tokio::select! {
            () = ended.cancelled() => {}
            _ = read_all(reader, &shared, &say, &hand) => {}
            _ = write_all(writer, queue, &shared) => {}
        }
        shared.end();
    };
    let pipe = Pipe {
        said,
        clients,
        control,
    };
    (pipe, moving)
}

/// Reads frames until the pipe ends or is out of step: a header, then its body; one too long for a frame is passed over
/// unread, and its connection closed.
async fn read_all<R: AsyncRead + Unpin>(
    reader: R,
    shared: &Arc<Shared>,
    say: &mpsc::UnboundedSender<Value>,
    hand: &mpsc::UnboundedSender<Client>,
) -> io::Result<()> {
    let mut reader = tokio::io::BufReader::with_capacity(READ_AT_ONCE, reader);
    loop {
        let id = reader.read_u32().await?;
        let length = reader.read_u32().await? as usize;
        if length == 0 || length > MAX_FRAME {
            // The control channel out of step is the pipe out of step; a window's is that window's alone.
            if id == CONTROL {
                return Ok(());
            }
            shared.close(id);
            let mut unread = (&mut reader).take(length as u64);
            tokio::io::copy(&mut unread, &mut tokio::io::sink()).await?;
            continue;
        }
        // One allocation, however finely the app splits a frame.
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body).await?;
        if id != CONTROL {
            // Read as the wire's by the connection's server, which closes it where it isn't.
            shared.arrived(id, body);
            continue;
        }
        let Ok(message) = wire::decode_json(&body) else {
            return Ok(());
        };
        heard(message, shared, say, hand);
    }
}

/// A control message: what it says of a connection done at once, the rest handed on.
fn heard(
    message: Value,
    shared: &Arc<Shared>,
    say: &mpsc::UnboundedSender<Value>,
    hand: &mpsc::UnboundedSender<Client>,
) {
    #[cfg(feature = "testing")]
    let opened_as = match message.get("as").and_then(Value::as_str) {
        Some("device") => Some(OpenedAs::Device),
        Some("actor") => Some(OpenedAs::Actor),
        _ => None,
    };
    match Connection::said(&message) {
        None => {
            let _ = say.send(message);
        }
        // Closed by the app: its server hears it go, and nothing is said back.
        Some(Connection::Close(id)) => {
            shared.ports().remove(&id);
        }
        Some(Connection::Open(id, role)) => {
            let mut ports = shared.ports();
            if ports.len() >= MOST_CONNECTIONS || ports.contains_key(&id) {
                // A number already in use, or one too many: refused, and closed whatever it was, so both ends agree it is.
                ports.remove(&id);
                drop(ports);
                return shared.post(&json!({ "type": "close-window", "c": id }));
            }
            let (frames, incoming) = mpsc::unbounded_channel();
            let served = Arc::new(AtomicBool::new(false));
            ports.insert(
                id,
                Port {
                    frames,
                    served: served.clone(),
                    held: 0,
                    held_bytes: 0,
                },
            );
            drop(ports);
            let _ = hand.send(Client {
                role,
                #[cfg(feature = "testing")]
                opened_as,
                incoming: PortIn {
                    frames: incoming,
                    served,
                },
                outgoing: PortOut {
                    id,
                    shared: Arc::downgrade(shared),
                },
            });
        }
    }
}

/// Writes what is queued, as many frames in one write as are waiting.
async fn write_all<W: AsyncWrite + Unpin>(
    writer: W,
    mut queue: mpsc::UnboundedReceiver<(u32, Vec<u8>)>,
    shared: &Shared,
) -> io::Result<()> {
    let mut writer = tokio::io::BufWriter::with_capacity(READ_AT_ONCE, writer);
    while let Some(first) = queue.recv().await {
        let mut written = 0;
        let mut next = Some(first);
        while let Some((id, body)) = next {
            // A body is under a frame's most, checked as it was queued, so its length fits.
            writer.write_u32(id).await?;
            writer.write_u32(body.len() as u32).await?;
            writer.write_all(&body).await?;
            written += body.len() + HEADER;
            next = queue.try_recv().ok();
        }
        writer.flush().await?;
        shared.waiting.fetch_sub(written, Ordering::AcqRel);
    }
    Ok(())
}
