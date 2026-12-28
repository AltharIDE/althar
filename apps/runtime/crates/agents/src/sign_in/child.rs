//! A login's process, as a sign-in hears it: what it prints on either stream, what the person tells the sign-in
//! meanwhile, and that it has gone, once all it said has been heard.

use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::Instant;

use crate::processes::{Exited, ProcessExit};

/// How long what it said last has to be heard once it has gone, where something it started holds its output.
const LAST_WORDS: Duration = Duration::from_millis(250);

/// What the person tells a sign-in under way.
pub(super) enum Told {
    /// A code the browser's page showed.
    Paste(String),
    /// Stop.
    Cancel,
}

/// What a sign-in hears.
pub(super) enum Heard {
    /// Some of its output.
    Out(String),
    /// Its output is over.
    OutOver,
    /// Some of its stderr.
    Err(String),
    /// Its stderr is over.
    ErrOver,
    /// It no longer reads what it is sent, though it hasn't gone.
    Deaf,
    /// It has gone, and all it said has been heard.
    Gone(ProcessExit),
    /// The person pasted a code.
    Paste(String),
    /// The person stopped it, or let go of it.
    Cancel,
}

pub(super) struct Child {
    pub stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
    /// Its stderr, until it closes; a piece that is none says it is over.
    stderr: Option<UnboundedReceiver<Option<String>>>,
    told: UnboundedReceiver<Told>,
    exited: Exited,
    gone: Option<(ProcessExit, Instant)>,
    deaf: bool,
}

impl Child {
    pub fn new(
        (stdin, stdout): (ChildStdin, ChildStdout),
        stderr: UnboundedReceiver<Option<String>>,
        told: UnboundedReceiver<Told>,
        exited: Exited,
    ) -> Self {
        Self {
            stdin: Some(stdin),
            stdout: Some(stdout),
            stderr: Some(stderr),
            told,
            exited,
            gone: None,
            deaf: false,
        }
    }

    /// Sends it a text; where it doesn't take it, that is heard next.
    pub async fn write(&mut self, text: &str) {
        let Some(stdin) = &mut self.stdin else {
            return;
        };
        if stdin.write_all(text.as_bytes()).await.is_err() {
            self.stdin = None;
            self.deaf = true;
        }
    }

    /// Waits for the person to stop it; what else they tell it goes to no one.
    pub async fn cancelled(&mut self) {
        while let Some(Told::Paste(_)) = self.told.recv().await {}
    }

    /// Waits for it to go.
    pub async fn exited(&self) -> ProcessExit {
        self.exited.wait().await
    }

    pub async fn next(&mut self) -> Heard {
        if std::mem::take(&mut self.deaf) {
            // One that went as it was written to has gone: what it said last says more.
            let exited = tokio::time::timeout(LAST_WORDS, self.exited.wait());
            if exited.await.is_err() {
                return Heard::Deaf;
            }
        }
        loop {
            let open = self.stdout.is_some() || self.stderr.is_some();
            if let (Some((exit, _)), false) = (&self.gone, open) {
                return Heard::Gone(exit.clone());
            }
            let until = self.gone.as_ref().map(|(_, until)| *until);
            tokio::select! {
                biased;
                told = self.told.recv() => return match told {
                    Some(Told::Paste(code)) => Heard::Paste(code),
                    Some(Told::Cancel) | None => Heard::Cancel,
                },
                out = read(&mut self.stdout) => return match out {
                    Some(text) => Heard::Out(text),
                    None => {
                        self.stdout = None;
                        Heard::OutOver
                    }
                },
                err = hear(&mut self.stderr) => return match err {
                    Some(text) => Heard::Err(text),
                    None => {
                        self.stderr = None;
                        Heard::ErrOver
                    }
                },
                exit = self.exited.wait(), if self.gone.is_none() => {
                    self.gone = Some((exit, Instant::now() + LAST_WORDS));
                }
                () = tokio::time::sleep_until(until.unwrap_or_else(Instant::now)), if until.is_some() => {
                    // Something it started holds its output: what it says isn't the login's.
                    self.stdout = None;
                    self.stderr = None;
                }
            }
        }
    }
}

/// The next of its output, none once it is over; one already over is waited on for ever.
async fn read(stdout: &mut Option<ChildStdout>) -> Option<String> {
    let Some(stdout) = stdout else {
        return std::future::pending().await;
    };
    let mut chunk = vec![0; 16 * 1024];
    match stdout.read(&mut chunk).await {
        Ok(0) | Err(_) => None,
        Ok(count) => Some(String::from_utf8_lossy(chunk.get(..count)?).into_owned()),
    }
}

/// The next of its stderr, as `read` its output.
async fn hear(stderr: &mut Option<UnboundedReceiver<Option<String>>>) -> Option<String> {
    match stderr {
        Some(stderr) => stderr.recv().await.flatten(),
        None => std::future::pending().await,
    }
}

/// A stream's whole lines, however its pieces came: a pipe keeps no writes' bounds.
#[derive(Default)]
pub(super) struct Lines(String);

impl Lines {
    /// The lines a piece ends.
    pub fn add(&mut self, piece: &str) -> Vec<String> {
        self.0.push_str(piece);
        let Some(end) = self.0.rfind('\n') else {
            return Vec::new();
        };
        let whole: String = self.0.drain(..=end).collect();
        let whole = whole.strip_suffix('\n').unwrap_or(&whole);
        whole.split('\n').map(str::to_owned).collect()
    }

    /// The last line, left unended, once the stream is over.
    pub fn rest(&mut self) -> Option<String> {
        Some(std::mem::take(&mut self.0)).filter(|rest| !rest.is_empty())
    }
}
