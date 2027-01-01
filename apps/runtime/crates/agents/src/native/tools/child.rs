//! What Althar's own agent runs: a command, or a server of the person's. Each is a process Althar owns whole, recorded by
//! the runtime before it starts, as it starts and once it is stopped, so one left by a crash is found.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::js::Decoder;
use althar_kit::machine::groups::StopReport;
use futures_util::future::BoxFuture;
use tokio::io::AsyncReadExt as _;
use tokio_util::sync::CancellationToken;

use super::super::Failed;
use super::{Bench, Output, Terminal, bounded};
use crate::processes::{Owned, SpawnOptions};
use crate::registry::LaunchSpec;

/// How long a process has to go once asked.
const GRACE: Duration = Duration::from_secs(2);

/// How long what an exited command wrote last is waited for.
const LAST_WORDS: Duration = Duration::from_millis(250);

/// A process as it is told apart from a later one of the same pid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeProcess {
    /// Its pid.
    pub pid: u32,
    /// The system's record of when it started.
    pub os_started_at: Option<String>,
    /// A digest of the environment it started with.
    pub environment_digest: String,
}

/// Records the processes the agent starts.
pub trait NativeProcesses: Send + Sync {
    /// One is about to start: gives the id it is recorded by.
    fn starting(&self, command: &str) -> BoxFuture<'static, Result<String, Failed>>;
    /// It started.
    fn started(&self, id: &str, process: NativeProcess) -> BoxFuture<'static, Result<(), Failed>>;
    /// It is over, and how its stop went: with none, it never started.
    fn stopped(
        &self,
        id: &str,
        report: Option<StopReport>,
    ) -> BoxFuture<'static, Result<(), Failed>>;
}

/// A process's record.
struct Record {
    keeper: Arc<dyn NativeProcesses>,
    id: String,
}

impl Record {
    async fn over(self, report: Option<StopReport>) {
        if self.keeper.stopped(&self.id, report).await.is_err() {
            tracing::warn!("Could not record a native agent child’s final state.");
        }
    }
}

/// A process of the agent's.
pub(super) struct Child {
    pub owned: Owned,
    /// Done once its stderr is over.
    heard_out: CancellationToken,
    record: Option<Record>,
}

impl Child {
    /// Stops it with all it started, and records how that went.
    pub async fn stop(self) {
        let report = self.owned.stop(GRACE).await;
        if let Some(record) = self.record {
            record.over(Some(report)).await;
        }
    }
}

impl Bench {
    /// Starts a process in the session's folder.
    pub(super) async fn start(&self, spec: &LaunchSpec) -> Result<Child, Failed> {
        let mut record = None;
        if let Some(keeper) = &self.keeper {
            let id = keeper.starting(&spec.command).await?;
            let keeper = Arc::clone(keeper);
            record = (!id.is_empty()).then_some(Record { keeper, id });
        }
        let heard_out = CancellationToken::new();
        let over = heard_out.clone();
        let options = SpawnOptions {
            stderr: Some(Arc::new(move |_, _, last| {
                if last {
                    over.cancel();
                }
            })),
            background: true,
            ..SpawnOptions::default()
        };
        let started = self.processes.spawn(spec, Path::new(&self.cwd), options);
        let owned = match started.await {
            Ok(owned) => owned,
            Err(failed) => {
                if let Some(record) = record {
                    record.over(None).await;
                }
                return Err(Failed(failed.reason));
            }
        };
        let process = NativeProcess {
            pid: owned.pid,
            os_started_at: owned.os_started_at.clone(),
            environment_digest: owned.environment_digest.clone(),
        };
        let child = Child {
            owned,
            heard_out,
            record,
        };
        if let Some(Record { keeper, id }) = &child.record
            && let Err(failed) = keeper.started(id, process).await
        {
            child.stop().await;
            return Err(failed);
        }
        Ok(child)
    }

    /// The person's shell with a command.
    fn shell(&self, command: &str) -> LaunchSpec {
        let mut spec = if cfg!(windows) {
            let shell = self.processes.parent().get("ComSpec");
            LaunchSpec::new(shell.unwrap_or("cmd.exe"), ["/d", "/s", "/c", command])
        } else {
            LaunchSpec::new("/bin/sh", ["-c", command])
        };
        spec.verbatim = cfg!(windows);
        spec.env = self.env.clone();
        spec
    }

    /// Runs a command to its end. Told to stop, all it started is stopped before this is over.
    pub async fn command(
        &self,
        command: &str,
        signal: &CancellationToken,
    ) -> Result<Output, Failed> {
        let mut child = self.start(&self.shell(command)).await?;
        let stdout = child.owned.take_stdio().map(|(_, stdout)| stdout);
        let ran = async {
            let mut said = String::new();
            let mut decoder = Decoder::default();
            if let Some(mut stdout) = stdout {
                let mut buffer = vec![0; 64 * 1024];
                loop {
                    let read = stdout.read(&mut buffer).await;
                    let read = read.map_err(|error| Failed(error.to_string()))?;
                    if read == 0 {
                        break;
                    }
                    let piece = buffer.get(..read).unwrap_or_default();
                    said = bounded(said + &decoder.read(piece));
                }
            }
            said.push_str(&decoder.end());
            let exit = child.owned.exited().wait().await;
            // Unless something it left behind still holds its stderr.
            let _ = tokio::time::timeout(LAST_WORDS, child.heard_out.cancelled()).await;
            Ok((said, exit))
        };
        let ran = tokio::select! {
            biased;
            () = signal.cancelled() => Err(Failed::new("The turn was stopped.")),
            ran = ran => ran,
        };
        let stderr = child.owned.stderr_tail().text();
        child.stop().await;
        let (mut said, exit) = ran?;
        if !stderr.is_empty() {
            said.push('\n');
            said.push_str(&stderr);
        }
        let code = exit.code.map(|code| code.to_string());
        let how = code.as_deref().or(exit.signal.as_deref());
        said.push_str(&format!("\n[Exit {}]", how.unwrap_or("unknown")));
        Ok(Output {
            // What it printed is cut short; how it ended, and the last of its errors, never are.
            text: said,
            images: Vec::new(),
            terminal: Some(Terminal {
                code: exit.code,
                signal: exit.signal,
            }),
        })
    }
}
