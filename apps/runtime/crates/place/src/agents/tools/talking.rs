//! A program of the person's talked to over its input and output, a line at a time: one of their servers, asked for its
//! tools, or an agent's own command, asked what it loads. Started in all of the environment it is given, with whatever it
//! starts, and stopped with it.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use althar_agents::processes::{Owned, ProcessExit, Processes, SpawnOptions, Told};
use althar_agents::registry::LaunchSpec;
use althar_agents::system::Variables;
use althar_kit::background::{Background, Scope};
use althar_kit::js;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::{ChildStdin, ChildStdout};

/// How much of the first a program wrote to its stderr is kept.
const STDERR_KEPT: usize = 2048;

/// How long one has to stop once it is asked to, before it is made to.
const STOPS_WITHIN: Duration = Duration::from_secs(2);

/// How long what is said last has to be read, once a program is over.
const LAST_WORDS: Duration = Duration::from_secs(2);

/// A program being talked to.
pub(super) struct Talking {
    owned: Owned,
    /// None once it is closed.
    input: Option<ChildStdin>,
    output: ChildStdout,
    stderr: tokio::sync::watch::Receiver<(String, bool)>,
    background: Background,
    scope: Arc<Scope>,
}

/// Why it wasn't started, as Node says it: whether it isn't there at all, and the rest in words.
pub(super) struct NotStarted {
    pub missing: bool,
    pub why: String,
}

impl Talking {
    /// Starts it in a folder, in this environment and no other.
    pub async fn start(
        (background, scope): (&Background, &Arc<Scope>),
        mut spec: LaunchSpec,
        env: Variables,
        cwd: &Path,
    ) -> Result<Self, NotStarted> {
        let (tell, stderr) = tokio::sync::watch::channel((String::new(), false));
        let tell = Mutex::new(tell);
        let told: Told = Arc::new(move |text, _, over| {
            let tell = tell.lock().unwrap_or_else(PoisonError::into_inner);
            tell.send_modify(|(kept, ended)| {
                if js::length(kept) < STDERR_KEPT {
                    kept.push_str(text);
                    let most = js::slice_to(kept, STDERR_KEPT).len();
                    kept.truncate(most);
                }
                *ended = *ended || over;
            });
        });
        spec.env = env.clone();
        let options = SpawnOptions {
            stderr: Some(told),
            ..SpawnOptions::default()
        };
        let processes = Processes::new(background, env);
        let started = processes.spawn(&spec, cwd, options);
        let mut owned = started.await.map_err(|failed| NotStarted {
            missing: failed.reason.ends_with("ENOENT"),
            why: failed.reason,
        })?;
        let Some((input, output)) = owned.take_stdio() else {
            return Err(NotStarted {
                missing: false,
                why: "it has no output".to_owned(),
            });
        };
        Ok(Self {
            owned,
            input: Some(input),
            output,
            stderr,
            background: background.clone(),
            scope: scope.clone(),
        })
    }

    /// Writes to it. One that closed its input hears nothing more, and is heard all the same.
    pub async fn write(&mut self, text: &str) {
        if let Some(input) = &mut self.input
            && input.write_all(text.as_bytes()).await.is_err()
        {
            self.input = None;
        }
    }

    /// The next of what it says, put after what was said; false once it says no more.
    pub async fn hear(&mut self, said: &mut Vec<u8>) -> bool {
        matches!(self.output.read_buf(said).await, Ok(1..))
    }

    /// How it went, and the first line of its stderr that says anything, once it has closed its output.
    pub async fn over(&mut self) -> (ProcessExit, Option<String>) {
        let exit = self.owned.exited().wait().await;
        let all = self.stderr.wait_for(|(_, ended)| *ended);
        // What it started may hold its stderr still.
        drop(tokio::time::timeout(LAST_WORDS, all).await);
        let stderr = self.stderr.borrow().0.clone();
        let first = stderr
            .split('\n')
            .map(js::trim)
            .find(|line| !line.is_empty());
        (exit, first.map(str::to_owned))
    }

    /// Stops it and what it started, on work of its own, and lets go of what it held (`its`) after it: nothing waits for it.
    pub fn stop(self, its: impl Send + 'static) {
        let Self {
            owned,
            background,
            scope,
            ..
        } = self;
        background.fork("AgentTools.stop", &scope, async move {
            owned.stop(STOPS_WITHIN).await;
            drop(its);
        });
    }
}
