//! Asking an agent's own control channel for an account's windows, in the account's home, and stopping it: a short-lived
//! process, started only for this. It reads no credential: the agent answers about its own sign-in. Both speak JSON-RPC
//! on stdio: Codex's app-server a message a line, after `initialize`; the server Copilot's SDK drives each after its
//! length, after the SDK's own `connect`, which a server from before it refuses and answers all the same.

use std::time::Duration;

use althar_kit::js::patterns;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::{ChildStdin, ChildStdout};

use super::{UsageRead, codex_usage, copilot_usage};
use crate::json::{parse, stringify};
use crate::processes::{Exited, Given, Owned, Processes, SpawnOptions, in_home};
use crate::registry::{Agent, UsageChannel};
use crate::system::Variables;

/// How an agent is asked.
#[derive(Clone, Debug)]
pub struct Asking {
    /// The account's home, as the agent's environment points at it; none for its usual folder.
    pub home: Variables,
    /// How long it has to answer.
    pub within: Duration,
}

impl Default for Asking {
    fn default() -> Self {
        Self {
            home: Variables::none(),
            within: Duration::from_secs(15),
        }
    }
}

/// How long an agent that has answered has to go before it is killed.
const GRACE: Duration = Duration::from_secs(2);

/// How long what an agent said last has to be read once it has gone, where something it started holds its output.
const LAST_WORDS: Duration = Duration::from_millis(250);

patterns! {
    LENGTH = any_case(r"content-length: *(\d+)");
}

/// Asks an agent for an account's windows. Cut short, nothing of it is left running.
pub async fn read_agent_usage(agent: &Agent, processes: &Processes, asking: &Asking) -> UsageRead {
    let name = &agent.name;
    let spec = match agent.usage_channel() {
        Ok(Some(spec)) => spec,
        Ok(None) => return UsageRead::failed(format!("{name} has no usage channel.")),
        Err(why) => return UsageRead::failed(why.to_string()),
    };
    let speaks = agent.usage.as_ref().map(|usage| usage.kind);
    let framed = speaks == Some(UsageChannel::CopilotSdkServer);
    // Only what an agent may inherit, and the account's home: never the whole environment.
    let (mut launched, env) = in_home(&spec, &asking.home, processes.parent(), Given::Allowed);
    launched.env = env;
    launched.on_device = None;
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir());
    let started = processes.spawn(&launched, &cwd, SpawnOptions::default());
    let mut owned = match started.await {
        Ok(owned) => owned,
        Err(failed) => return UsageRead::failed(failed.reason),
    };
    let asked = conversation(&mut owned, framed);
    let read = match tokio::time::timeout(asking.within, asked).await {
        Err(_) => UsageRead::failed(format!("{name} didn’t answer in time.")),
        Ok(Err(Ended::Stopped)) => UsageRead::failed(format!("{name} stopped before it answered.")),
        Ok(Err(Ended::Deaf)) => UsageRead::failed(format!("{name} stopped listening.")),
        Ok(Err(Ended::Refused(why))) => UsageRead::Failed { message: why },
        Ok(Ok(answer)) => {
            let now = processes.background().clock().now_millis();
            if framed {
                copilot_usage(&answer, now)
            } else {
                codex_usage(&answer, now)
            }
        }
    };
    owned.stop(GRACE).await;
    read
}

/// Why there is no answer.
enum Ended {
    /// The agent went.
    Stopped,
    /// It closed its input.
    Deaf,
    /// It refused, in its own words.
    Refused(String),
}

async fn conversation(owned: &mut Owned, framed: bool) -> Result<Value, Ended> {
    let (stdin, stdout) = owned.take_stdio().ok_or(Ended::Stopped)?;
    let mut channel = Channel {
        framed,
        stdin,
        stdout,
        exited: owned.exited(),
        said: Vec::new(),
        next: 0,
    };
    if framed {
        // The SDK's handshake, whatever a server from before it says of it.
        match channel.ask("connect", Some(json!({}))).await {
            Ok(_) | Err(Ended::Refused(_)) => {}
            Err(ended) => return Err(ended),
        }
        return channel.ask("account.getQuota", Some(json!({}))).await;
    }
    let client = json!({ "clientInfo": { "name": "althar", "title": "Althar", "version": "0" } });
    channel.ask("initialize", Some(client)).await?;
    let ready = json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} });
    channel.write(&ready).await?;
    channel.ask("account/rateLimits/read", None).await
}

struct Channel {
    framed: bool,
    stdin: ChildStdin,
    stdout: ChildStdout,
    exited: Exited,
    /// What it has said that isn't read yet.
    said: Vec<u8>,
    next: u64,
}

impl Channel {
    async fn write(&mut self, message: &Value) -> Result<(), Ended> {
        let text = stringify(message);
        let message = if self.framed {
            format!("Content-Length: {}\r\n\r\n{text}", text.len())
        } else {
            format!("{text}\n")
        };
        let written = self.stdin.write_all(message.as_bytes()).await;
        written.map_err(|_| Ended::Deaf)
    }

    /// Asks, and gives the answer to that: a request or a notice of the agent's own carries a method, and may reuse an id.
    async fn ask(&mut self, method: &str, params: Option<Value>) -> Result<Value, Ended> {
        self.next += 1;
        let id = self.next;
        let mut asked = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        if let (Some(fields), Some(params)) = (asked.as_object_mut(), params) {
            fields.insert("params".to_owned(), params);
        }
        self.write(&asked).await?;
        loop {
            let Some(text) = self.next_message() else {
                self.more().await?;
                continue;
            };
            let Ok(Value::Object(mut message)) = parse(&text) else {
                continue;
            };
            let from = message.get("id");
            if let Some(method) = message.get("method") {
                // A request of the agent's own is refused at once, as Copilot's SDK refuses one it has no handler for, so
                // a server that waits on the answer goes on; a notice has no id to answer.
                if from.is_some_and(|id| id.is_number() || id.is_string()) {
                    let method = method
                        .as_str()
                        .map_or_else(|| stringify(method), str::to_owned);
                    let error =
                        json!({ "code": -32601, "message": format!("Unhandled method {method}") });
                    let refusal = json!({ "jsonrpc": "2.0", "id": from, "error": error });
                    self.write(&refusal).await?;
                }
                continue;
            }
            if from.and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(error) = message.get("error").filter(|error| error.is_object()) {
                let why = error.get("message").and_then(Value::as_str);
                return Err(Ended::Refused(
                    why.unwrap_or("The agent refused.").to_owned(),
                ));
            }
            return Ok(message.remove("result").unwrap_or_default());
        }
    }

    /// Waits for it to say more.
    async fn more(&mut self) -> Result<(), Ended> {
        let mut chunk = vec![0; 16 * 1024];
        let read = tokio::select! {
            biased;
            read = self.stdout.read(&mut chunk) => read,
            _ = self.exited.wait() => {
                let last = tokio::time::timeout(LAST_WORDS, self.stdout.read(&mut chunk)).await;
                last.unwrap_or(Ok(0))
            }
        };
        match read {
            Ok(count @ 1..) => {
                self.said
                    .extend_from_slice(chunk.get(..count).unwrap_or_default());
                Ok(())
            }
            Ok(0) | Err(_) => {
                self.exited.wait().await;
                Err(Ended::Stopped)
            }
        }
    }

    /// The next message, taken off the front of what it has said so far: none until the whole of it has come. One whose
    /// header has no length can't say where it ends: the header is passed over.
    fn next_message(&mut self) -> Option<String> {
        let (from, to) = if self.framed {
            let head = self
                .said
                .windows(4)
                .position(|bytes| bytes == b"\r\n\r\n")?;
            let header = String::from_utf8_lossy(self.said.get(..head)?).into_owned();
            let [_, length] = LENGTH.exec::<2>(&header).unwrap_or_default();
            // One longer than can be counted never comes whole.
            let length = length.map_or(0, |digits| digits.parse().unwrap_or(usize::MAX));
            (head + 4, (head + 4).saturating_add(length))
        } else {
            let end = self.said.iter().position(|byte| *byte == b'\n')?;
            (0, end)
        };
        let text = String::from_utf8_lossy(self.said.get(from..to)?).into_owned();
        self.said.drain(..if self.framed { to } else { to + 1 });
        Some(text)
    }
}
