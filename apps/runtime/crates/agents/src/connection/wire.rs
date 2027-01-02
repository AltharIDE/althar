//! A connection's messages on its two streams: one of JSON on each line, read as they come and written in the order they
//! were sent, and each chunk of either told to whoever keeps the raw protocol.

use std::sync::{Arc, Mutex, PoisonError};

use althar_kit::background::{Closed, Queue};
use althar_kit::js;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

use super::rpc::{Peer, Rpc, closed_error, parse_error};
use crate::json::{parse, stringify};
use crate::processes::{Capture, CapturedFrame, Direction};

/// The longest message that is read: 32 MiB. A longer one closes the connection, as nothing after it can be told apart.
pub const LONGEST_MESSAGE: usize = 32 * 1024 * 1024;

/// What an agent writes to and reads from.
pub type Input = Box<dyn AsyncWrite + Send + Unpin>;
/// What an agent's messages are read from.
pub type Output = Box<dyn AsyncRead + Send + Unpin>;

/// Numbers and tells the chunks of both streams, in the order they crossed.
#[derive(Clone)]
pub(crate) struct Tap(Option<Arc<(Capture, Mutex<u64>)>>);

impl Tap {
    pub(crate) fn new(capture: Option<Capture>) -> Self {
        Self(capture.map(|capture| Arc::new((capture, Mutex::new(0)))))
    }

    fn told(&self, direction: Direction, bytes: &[u8]) {
        let Some(tap) = &self.0 else { return };
        // Held while it is told, so the numbers come in order.
        let mut sequence = tap.1.lock().unwrap_or_else(PoisonError::into_inner);
        *sequence += 1;
        (tap.0)(CapturedFrame {
            sequence: *sequence,
            direction,
            bytes: bytes.to_vec(),
        });
    }
}

/// Splits what is read into lines, holding no more of one than the longest message.
#[derive(Default)]
struct Lines {
    held: Vec<u8>,
    /// How much of what is held has no end of line in it.
    seen: usize,
}

struct TooLong;

impl Lines {
    /// The next whole line, without its end.
    fn next(&mut self) -> Result<Option<Vec<u8>>, TooLong> {
        let end = self.held[self.seen..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map(|at| self.seen + at);
        let line = &self.held[..end.unwrap_or(self.held.len())];
        let length = line.strip_suffix(b"\r").unwrap_or(line).len();
        if length > LONGEST_MESSAGE {
            return Err(TooLong);
        }
        let Some(end) = end else {
            self.seen = self.held.len();
            return Ok(None);
        };
        let mut line: Vec<u8> = self.held.drain(..=end).collect();
        line.truncate(length);
        self.seen = 0;
        Ok(Some(line))
    }

    /// What is left when the stream ends, a line with no end.
    fn last(&mut self) -> Option<Vec<u8>> {
        let mut line = std::mem::take(&mut self.held);
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        (!line.is_empty()).then_some(line)
    }
}

/// Reads one line, as `peer` hears it.
fn read_line(line: &[u8], rpc: &Rpc, out: &Queue<String>, peer: &dyn Peer) {
    let text = String::from_utf8_lossy(line);
    let text = js::trim(text.strip_prefix('\u{feff}').unwrap_or(&text));
    if text.is_empty() {
        return;
    }
    match parse(text) {
        Ok(message) => rpc.received(message, peer),
        Err(_) => {
            out.offer(stringify(&parse_error()));
        }
    }
}

/// Reads an agent's messages until its stream ends or breaks, then closes the connection.
pub(crate) async fn read(
    mut from: Output,
    tap: Tap,
    rpc: Rpc,
    out: Queue<String>,
    peer: Arc<dyn Peer>,
) {
    let mut lines = Lines::default();
    let mut buffer = vec![0; 64 * 1024];
    let why = loop {
        let count = tokio::select! {
            biased;
            () = rpc.closed() => return,
            read = from.read(&mut buffer) => match read {
                Ok(0) => break None,
                Ok(count) => count,
                Err(error) => break Some(json!({ "message": error.to_string() })),
            },
        };
        tap.told(Direction::FromAgent, &buffer[..count]);
        lines.held.extend_from_slice(&buffer[..count]);
        let over = loop {
            match lines.next() {
                Ok(Some(line)) => read_line(&line, &rpc, &out, &*peer),
                Ok(None) => break false,
                Err(TooLong) => break true,
            }
        };
        if over {
            break Some(json!({
                "message": format!("Incoming ACP data exceeds the configured {LONGEST_MESSAGE} byte limit"),
            }));
        }
    };
    if why.is_none()
        && let Some(line) = lines.last()
    {
        read_line(&line, &rpc, &out, &*peer);
    }
    rpc.close(why.unwrap_or_else(closed_error));
}

/// Writes what is sent to an agent, each message on a line of its own. One that can't be written closes the connection.
/// It holds the agent's input open for as long as it runs.
pub(crate) async fn write(
    looping: althar_kit::background::Loop,
    mut to: Input,
    tap: Tap,
    rpc: Rpc,
    out: Queue<String>,
) -> Result<(), Closed> {
    loop {
        let mut line = looping.take(&out).await?;
        line.push('\n');
        if rpc.is_closed() {
            continue;
        }
        tap.told(Direction::ToAgent, line.as_bytes());
        let written = async {
            to.write_all(line.as_bytes()).await?;
            to.flush().await
        };
        if let Err(error) = written.await {
            let why: Value = json!({ "message": error.to_string() });
            rpc.close(why);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use althar_kit::background::{Background, Scope};

    use super::*;

    /// What an agent on Windows goes by, where nothing else can ask it to.
    #[tokio::test]
    async fn an_agents_input_ends_once_it_is_hung_up_on() {
        let (ours, mut its) = tokio::io::duplex(4096);
        let (background, scope) = (Background::process(), Scope::new());
        let out = Queue::unbounded();
        let rpc = Rpc::new(out.clone());
        let (tap, on) = (Tap::new(None), rpc.clone());
        background.run("writing to an agent", &scope, |looping| async move {
            let _ = write(looping, Box::new(ours), tap, on, out).await;
        });
        rpc.notify("session/cancel", json!({})).unwrap();
        let mut heard = [0; 1];
        its.read_exact(&mut heard).await.unwrap();
        rpc.close(closed_error());
        rpc.hangs_up();
        let mut rest = String::new();
        let ends = tokio::time::timeout(Duration::from_secs(5), its.read_to_string(&mut rest));
        ends.await.expect("its input never ended").unwrap();
        assert!(rest.ends_with("}\n"), "{rest}");
    }
}
