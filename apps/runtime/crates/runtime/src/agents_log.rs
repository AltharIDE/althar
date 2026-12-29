//! What each agent's process writes to its stderr, in agents.log, in the folder the app keeps its logs in (`agentsLog`,
//! apps/desktop/src/runtime/logging.ts, on packages/runtime/src/kit/files/logFile.ts): each line with when it came, its
//! agent and its process. This process alone writes the file. One that grows past its size starts afresh, the ones before it
//! kept beside it as agents.1.log and on, up to a few; what is older than a week goes as the file is opened or turned over.
//!
//! Agents write from their own threads, which never wait for the disk: what they say is queued, and written by one loop.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use althar_kit::background::{Background, Queue, Scope};
use althar_kit::clock::{SharedClock, iso_of_millis};
use althar_rt_place::agents::reaching::AgentStderr;

/// How long a log is kept (`KEPT_FOR`).
const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// The size the file turns over at.
const MOST: u64 = 2_000_000;
/// How many earlier files are kept beside it.
const KEEP: usize = 4;
/// A line longer than this is cut, so one runaway line can't fill the file (`LONGEST_LINE`).
const LONGEST: usize = 4_000;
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
            self.file.raw(&rest, &tag, at);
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
        self.file.raw(&whole, &tag, at);
    }
}

/// One of the app's log files, and those before it.
struct LogFile {
    folder: PathBuf,
    name: &'static str,
    file: Option<File>,
    size: u64,
}

impl LogFile {
    fn open(folder: &Path, name: &'static str, now: SystemTime) -> io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let mut log = Self {
            folder: folder.to_owned(),
            name,
            file: None,
            size: 0,
        };
        // A file last written to more than a week ago starts afresh, so a quiet app's log doesn't hold old lines for ever.
        if log.is_old(&log.at(0), now) {
            log.move_on();
        }
        log.prune(now);
        log.reopen()?;
        Ok(log)
    }

    /// Its files, the current one first: name.log, name.1.log, …
    fn at(&self, back: usize) -> PathBuf {
        let name = self.name;
        self.folder.join(match back {
            0 => format!("{name}.log"),
            back => format!("{name}.{back}.log"),
        })
    }

    fn is_old(&self, path: &Path, now: SystemTime) -> bool {
        let modified = std::fs::metadata(path).and_then(|found| found.modified());
        modified.is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEPT_FOR))
    }

    /// Each file takes the name of the one before it, the oldest going.
    fn move_on(&self) {
        for back in (0..KEEP).rev() {
            // Not there yet, for most.
            let _ = std::fs::rename(self.at(back), self.at(back + 1));
        }
    }

    /// Takes away what is older than it is kept for, and what is beyond the files it keeps.
    fn prune(&self, now: SystemTime) {
        let Ok(found) = std::fs::read_dir(&self.folder) else {
            return;
        };
        for one in found.filter_map(Result::ok) {
            let entry = one.file_name();
            let back = entry
                .to_str()
                .and_then(|entry| entry.strip_prefix(self.name)?.strip_prefix('.'))
                .and_then(|entry| entry.strip_suffix(".log")?.parse::<usize>().ok());
            if back.is_some_and(|back| back > KEEP || self.is_old(&one.path(), now)) {
                let _ = std::fs::remove_file(one.path());
            }
        }
    }

    fn reopen(&mut self) -> io::Result<()> {
        let file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.at(0))?;
        self.size = file.metadata()?.len();
        self.file = Some(file);
        Ok(())
    }

    /// Text as it came, a line at a time, each with when it came and `tag`. A log that can't be written is no reason to stop
    /// what was logging.
    fn raw(&mut self, text: &str, tag: &str, at: i64) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let stamp = iso_of_millis(at);
        for line in text.strip_suffix('\n').unwrap_or(&text).split('\n') {
            let mut kept: String = line.chars().take(LONGEST).collect();
            if kept.len() < line.len() {
                kept.push('…');
            }
            self.write(&format!("{stamp} {tag} {kept}\n"));
        }
    }

    fn write(&mut self, line: &str) {
        let length = line.len() as u64;
        if self.size > 0 && self.size + length > MOST {
            self.file = None;
            self.move_on();
            self.prune(SystemTime::now());
            let _ = self.reopen();
        }
        if let Some(file) = &mut self.file
            && file.write_all(line.as_bytes()).is_ok()
        {
            self.size += length;
        }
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

    #[test]
    fn turns_over_and_keeps_a_few() {
        let folder = tempfile::tempdir().unwrap();
        for back in 0..=5 {
            let name = match back {
                0 => "agents.log".to_owned(),
                back => format!("agents.{back}.log"),
            };
            std::fs::write(folder.path().join(name), format!("{back}\n")).unwrap();
        }
        let mut log = streams(folder.path());
        // What is beyond those it keeps goes as it opens.
        assert!(!folder.path().join("agents.5.log").exists());
        log.file.size = MOST;
        log.hear(piece(7, "fresh\n"));
        assert!(said(folder.path(), "agents.log").ends_with(" codex[7] fresh\n"));
        assert_eq!(said(folder.path(), "agents.1.log"), "0\n");
        assert_eq!(said(folder.path(), "agents.4.log"), "3\n");
    }

    #[test]
    fn starts_afresh_after_a_week() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("agents.log"), "old\n").unwrap();
        std::fs::write(folder.path().join("agents.1.log"), "older\n").unwrap();
        let later = SystemTime::now() + KEPT_FOR + Duration::from_secs(60);
        LogFile::open(folder.path(), "agents", later).unwrap();
        assert_eq!(said(folder.path(), "agents.log"), "");
        assert!(!folder.path().join("agents.1.log").exists());
        assert!(!folder.path().join("agents.2.log").exists());
    }
}
