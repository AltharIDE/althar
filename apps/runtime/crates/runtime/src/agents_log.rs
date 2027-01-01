//! What each agent's process writes to its stderr, in agents.log, in the folder the app keeps its logs in (`agentsLog`,
//! apps/desktop/src/runtime/logging.ts, on packages/runtime/src/kit/files/logFile.ts): each line with when it came, its
//! agent and its process ([`crate::log_file`]).
//!
//! Agents write from their own threads, which never wait for the disk: what they say is queued, and written by one loop.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use althar_kit::background::{Background, Queue, Scope};
use althar_kit::clock::SharedClock;
use althar_rt_place::agents::reaching::AgentStderr;

use crate::log_file::{LONGEST, LogFile};

/// The most agents' processes whose half-written line is held at once; the oldest is written out to make room.
const HELD: usize = 64;
/// How many pieces wait for the disk: past these the oldest go, so an agent that never stops writing can't fill the memory.
const WAITING: usize = 4_096;

/// A piece of what a process wrote, or that it writes no more.
struct Piece {
    tag: String,
    pid: u32,
    text: String,
    ended: bool,
    at: i64,
}

/// Where the agents' stderr goes, until its loop ends with `scope`: written by then, but for what came last. None where the
/// app gave no folder, or the file can't be opened, as its line in the log says.
pub fn agents_log(
    folder: Option<&Path>,
    background: &Background,
    scope: &Scope,
) -> Option<AgentStderr> {
    let folder = folder?;
    let opened = LogFile::open(folder, "agents", SystemTime::now());
    let mut log = match opened {
        Ok(file) => Streams::over(file),
        Err(error) => {
            tracing::warn!(%error, "The agents' log couldn't be opened");
            return None;
        }
    };
    let pieces: Queue<Piece> = Queue::sliding(WAITING);
    let clock: SharedClock = background.clock().clone();
    let coming = pieces.clone();
    background.run("Host.agentsLog", scope, move |looping| async move {
        while let Ok(piece) = looping.take(&coming).await {
            let writing = tokio::task::spawn_blocking(move || {
                log.hear(piece);
                log
            });
            match looping.round(writing).await {
                Ok(back) => log = back,
                Err(_) => return,
            }
        }
    });
    Some(Arc::new(
        move |agent: &str, chunk: &str, pid: u32, ended: bool| {
            pieces.offer(Piece {
                tag: format!("{agent}[{pid}]"),
                pid,
                text: chunk.to_owned(),
                ended,
                at: clock.now_millis(),
            });
        },
    ))
}

/// The processes heard, each with the line it hasn't ended.
struct Streams {
    file: LogFile,
    /// By process, with its tag; `order` says which came first.
    held: HashMap<u32, (String, String)>,
    order: Vec<u32>,
}

impl Streams {
    fn over(file: LogFile) -> Self {
        Self {
            file,
            held: HashMap::new(),
            order: Vec::new(),
        }
    }

    /// Writes out the line a process has begun, and holds nothing more of it.
    fn end(&mut self, pid: u32, at: i64) {
        self.order.retain(|known| *known != pid);
        if let Some((tag, rest)) = self.held.remove(&pid)
            && !rest.is_empty()
        {
            self.file.raw(&rest, Some(&tag), at);
        }
    }

    fn hear(&mut self, piece: Piece) {
        let Piece {
            tag,
            pid,
            text,
            ended,
            at,
        } = piece;
        if ended {
            return self.end(pid, at);
        }
        if !self.order.contains(&pid) {
            self.held.insert(pid, (tag.clone(), String::new()));
            self.order.push(pid);
            if self.order.len() > HELD {
                self.end(self.order[0], at);
            }
        }
        let Some((_, rest)) = self.held.get_mut(&pid) else {
            return;
        };
        rest.push_str(&text);
        // A line with no end in sight is written as it is once it is long enough to cut anyway.
        let whole = match rest.rfind('\n') {
            Some(end) => {
                let after = rest.split_off(end + 1);
                std::mem::replace(rest, after)
            }
            None if rest.len() > LONGEST => std::mem::take(rest),
            None => return,
        };
        self.file.raw(&whole, Some(&tag), at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 14 November 2023, as the store writes it.
    const AT: i64 = 1_700_000_000_000;

    fn piece(pid: u32, text: &str) -> Piece {
        Piece {
            tag: format!("codex[{pid}]"),
            pid,
            text: text.to_owned(),
            ended: text.is_empty(),
            at: AT,
        }
    }

    fn streams(folder: &Path) -> Streams {
        Streams::over(LogFile::open(folder, "agents", SystemTime::now()).unwrap())
    }

    fn said(folder: &Path, name: &str) -> String {
        std::fs::read_to_string(folder.join(name)).unwrap_or_default()
    }

    #[test]
    fn keeps_whole_lines_each_with_whose_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let mut log = streams(folder.path());
        log.hear(piece(7, "one\ntw"));
        log.hear(piece(8, "another's\r\n"));
        log.hear(piece(7, "o\nthe la"));
        log.hear(piece(7, "st"));
        log.hear(piece(7, ""));
        // Its stderr is over: said again, it holds nothing.
        log.hear(piece(7, ""));
        let stamp = "2023-11-14T22:13:20.000Z";
        assert_eq!(
            said(folder.path(), "agents.log"),
            [
                "codex[7] one",
                "codex[8] another's",
                "codex[7] two",
                "codex[7] the last"
            ]
            .map(|line| format!("{stamp} {line}\n"))
            .concat()
        );
    }

    #[test]
    fn cuts_a_line_that_never_ends() {
        let folder = tempfile::tempdir().unwrap();
        let mut log = streams(folder.path());
        log.hear(piece(7, &"a".repeat(LONGEST + 1)));
        let kept = said(folder.path(), "agents.log");
        assert!(kept.ends_with(&format!(" {}…\n", "a".repeat(LONGEST))));
    }

    #[test]
    fn holds_so_many_processes_lines() {
        let folder = tempfile::tempdir().unwrap();
        let mut log = streams(folder.path());
        for pid in 0..=u32::try_from(HELD).unwrap() {
            log.hear(piece(pid, "begun"));
        }
        // The first is written out to make room.
        assert!(said(folder.path(), "agents.log").ends_with(" codex[0] begun\n"));
        assert_eq!(log.held.len(), HELD);
    }
}
