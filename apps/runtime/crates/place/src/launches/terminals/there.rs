//! A person's terminal in a task's folder on its worker (`workerPty`, packages/runtime/src/workspace/launches/terminals.ts): a shell in
//! a pseudo-terminal there, held as one here is.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use althar_kit::background::{Background, Scope};
use althar_kit::machine::terminal::{Exit, Screen, Shell, Terminal};
use althar_rt_workers::execution::{At, Execution, Held, HowOpens, Shows, Started};
use althar_rt_workers::runs::commands::{Managed, Outcome};
use futures_util::future::BoxFuture;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, duplex};
use tokio::sync::{Notify, mpsc};

use super::super::launch::locked;

/// How much of what it prints waits for its windows before it is held there.
const HELD_OVER: usize = 256 * 1024;
const PIPE: usize = 64 * 1024;

/// Where a terminal opens on a worker, and what its opening is asked for by.
pub struct There {
    pub execution: Execution,
    pub background: Background,
    pub worker_id: String,
    pub project_id: String,
    pub worktree: String,
    /// Within the repository's folder there: empty for its root.
    pub directory: String,
    pub how: HowOpens,
}

/// What runs in front there, as its worker says it. The first it says does is its shell.
#[derive(Default)]
struct Fronts {
    shell: Option<String>,
    front: String,
}

struct TheirScreen {
    process: Managed,
    fronts: Arc<Mutex<Fronts>>,
}

impl Screen for TheirScreen {
    fn resize(&self, cols: u16, rows: u16) {
        self.process.resize(cols.into(), rows.into());
    }

    fn front(&self) -> Option<String> {
        Some(locked(&self.fronts).front.clone())
    }

    fn shell(&self) -> Option<String> {
        let shell = locked(&self.fronts).shell.clone();
        Some(shell.unwrap_or_else(|| "shell".to_owned()))
    }
}

struct TheirShell {
    process: Managed,
    held: Option<Held>,
}

impl Shell for TheirShell {
    fn ended(&mut self) -> BoxFuture<'_, Exit> {
        Box::pin(async {
            let ended = self.process.exit.known_then().await;
            let code = ended.map_or(1, |ended| match (ended.code, ended.outcome) {
                (Some(code), _) => code.into(),
                (None, Outcome::Stopped) => 0,
                (None, _) => 1,
            });
            Exit {
                code,
                signalled: false,
            }
        })
    }

    fn hang_up(&mut self) {
        // Let go of, it is stopped there.
        drop(self.held.take());
    }

    fn kill(&mut self) {
        self.hang_up();
    }
}

impl There {
    /// Opens it, its task's folder there first where nothing of the task has it open; or why it can't.
    pub(super) async fn opens(
        self,
        cols: u16,
        rows: u16,
        scope: &Scope,
    ) -> Result<Terminal, String> {
        let (said, mut hears) = mpsc::unbounded_channel::<Vec<u8>>();
        let waiting = Arc::new(AtomicUsize::new(0));
        let moved = Arc::new(Notify::new());
        let fronts = Arc::new(Mutex::new(Fronts::default()));
        let shows = Shows {
            cols: cols.into(),
            rows: rows.into(),
            hears: {
                let (waiting, moved) = (waiting.clone(), moved.clone());
                Arc::new(move |bytes| {
                    waiting.fetch_add(bytes.len(), Ordering::Relaxed);
                    // Nobody reads it any more: it closes.
                    let _ = said.send(bytes.to_vec());
                    moved.notify_one();
                })
            },
            fronts: {
                let fronts = fronts.clone();
                Arc::new(move |name| {
                    let mut fronts = locked(&fronts);
                    fronts.shell.get_or_insert_with(|| name.to_owned());
                    name.clone_into(&mut fronts.front);
                })
            },
        };
        let at = At {
            worker_id: &self.worker_id,
            project_id: &self.project_id,
            worktree: &self.worktree,
        };
        let opened = self
            .execution
            .opens_terminal(at, Some(self.how), &self.directory, shows);
        let Started { process, held, .. } = opened.await.map_err(|error| error.message)?;

        // What it prints, to whoever reads it here; and it is held there while that can't keep up.
        let (output, mut prints) = duplex(PIPE);
        let (left, read) = (waiting.clone(), moved.clone());
        let background = &self.background;
        background.run("Terminals.there", scope, |_| async move {
            while let Some(bytes) = hears.recv().await {
                let is_gone = prints.write_all(&bytes).await.is_err();
                left.fetch_sub(bytes.len(), Ordering::Relaxed);
                read.notify_one();
                if is_gone {
                    return;
                }
            }
        });
        let flow = process.clone();
        background.run("Terminals.flow", scope, |_| async move {
            let mut is_held = false;
            loop {
                tokio::select! {
                    _ = flow.exit.known_then() => return,
                    () = moved.notified() => {}
                }
                let is_over = waiting.load(Ordering::Relaxed) > HELD_OVER;
                if is_over != is_held {
                    is_held = is_over;
                    flow.hold(is_held);
                }
            }
        });
        let (input, mut typed) = duplex(PIPE);
        let types = process.clone();
        background.run("Terminals.typed", scope, |_| async move {
            let mut bytes = vec![0; 4096];
            // Refused, its shell has ended, which its end says.
            while let Ok(count @ 1..) = typed.read(&mut bytes).await {
                if types.write(&bytes[..count]).await.is_err() {
                    return;
                }
            }
        });
        Ok(Terminal {
            pid: 0,
            output: Box::new(output),
            input: Box::new(input),
            screen: Box::new(TheirScreen {
                process: process.clone(),
                fronts,
            }),
            shell: Box::new(TheirShell {
                process,
                held: Some(held),
            }),
        })
    }
}
