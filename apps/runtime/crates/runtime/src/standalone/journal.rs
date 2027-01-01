//! What each agent's process writes to its stderr, in the workspace's journal (apps/host/src/workspace/agentLog.ts), as the
//! desktop keeps it in agents.log: an MCP server that wouldn't start, a sign-in that lapsed, an agent's own crash. One JSON
//! line per line the agent wrote, tagged with the agent and its process: `journalctl --user -u althar-host` shows them.
//!
//! What looks like a credential is taken out first, as from a failed command's output (`redact`): a token a server prints
//! stays out of the journal. The journal keeps at most so many lines of the unit in its window (`LogRateLimitBurst` in
//! `LogRateLimitIntervalSec`), and drops the rest, the workspace's own warnings too; so agents together write at most
//! [`LINES`] in that window, and each of them [`AGENT_LINES`], and past that what one says is dropped, a line saying how many
//! once the window is over. Each write is whole lines no longer than a pipe writes whole, so none breaks into the
//! workspace's own. A process's last words without a newline go as its stderr ends.

use std::collections::{BTreeMap, VecDeque};
use std::io::Write as _;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, Queue, Scope};
use althar_rt_place::agents::reaching::AgentStderr;
use althar_rt_store::redact::redact;
use serde_json::{Map, Value, json};

/// The most agents' processes whose half-written line is held at once; the oldest is written out to make room.
const HELD: usize = 64;
/// A line longer than this is written as it stands, in pieces, so one process can't hold the journal's line: redacted as
/// one, so no piece's end cuts what `redact` would take out in two.
const LONGEST: usize = 8 * 1024;
/// The journal's window for the unit, and how many lines agents together, and each, may write in it.
const WINDOW: i64 = 30_000;
const LINES: usize = 400;
const AGENT_LINES: usize = 150;
/// The most bytes one write takes: what a pipe writes whole, so a line never breaks into the workspace's own.
const WHOLE: usize = 4096;
/// How many pieces wait for the journal: past these the oldest go, so an agent that never stops writing can't fill the memory.
const WAITING: usize = 4_096;

/// A piece of what a process wrote, or its last.
struct Piece {
    agent: String,
    pid: u32,
    text: String,
    ended: bool,
}

/// Where the agents' stderr goes, until its loop ends with `scope`.
pub fn journal(background: &Background, scope: &Scope) -> AgentStderr {
    let pieces: Queue<Piece> = Queue::sliding(WAITING);
    let (coming, clock) = (pieces.clone(), background.clock().clone());
    background.run("Host.agentsJournal", scope, move |looping| async move {
        let mut journal = Journal::default();
        loop {
            let lines = match journal.telling(clock.now_millis()) {
                Some(wait) => match looping.take_within(&coming, wait).await {
                    Ok(Some(piece)) => journal.hear(piece, clock.now_millis()),
                    Ok(None) => journal.roll(clock.now_millis()),
                    Err(_) => return,
                },
                None => match looping.take(&coming).await {
                    Ok(piece) => journal.hear(piece, clock.now_millis()),
                    Err(_) => return,
                },
            };
            if !lines.is_empty() {
                let written = tokio::task::spawn_blocking(move || write(&lines));
                // A journal that takes no more is no reason to stop what was heard.
                let _ = looping.round(written).await;
            }
        }
    });
    Arc::new(move |agent: &str, chunk: &str, pid: u32, ended: bool| {
        pieces.offer(Piece {
            agent: agent.to_owned(),
            pid,
            text: chunk.to_owned(),
            ended,
        });
    })
}

/// Writes lines, as many at a time as go whole.
fn write(lines: &[String]) {
    let mut out = std::io::stderr().lock();
    for batch in batches(lines) {
        let _ = out.write_all(batch.as_bytes());
    }
}

fn batches(lines: &[String]) -> Vec<String> {
    let mut batches: Vec<String> = Vec::new();
    for line in lines {
        match batches.last_mut() {
            Some(last) if last.len() + line.len() <= WHOLE => last.push_str(line),
            _ => batches.push(line.clone()),
        }
    }
    batches
}

/// One line as the journal keeps it, in pieces where it would be longer than one whole write.
fn lines_of(fields: &Map<String, Value>, text: &str, lines: &mut Vec<String>) {
    let mut said = fields.clone();
    said.insert("stderr".to_owned(), text.into());
    let line = format!("{}\n", Value::Object(said));
    let middle = text.len().div_ceil(2);
    let middle = (middle..text.len()).find(|at| text.is_char_boundary(*at));
    match middle {
        Some(middle) if line.len() > WHOLE => {
            lines_of(fields, &text[..middle], lines);
            lines_of(fields, &text[middle..], lines);
        }
        _ => lines.push(line),
    }
}

/// What an agent wrote in this window.
#[derive(Default)]
struct Counted {
    lines: usize,
    dropped: usize,
}

#[derive(Default)]
struct Journal {
    /// Each process's line not ended yet, the oldest first.
    held: VecDeque<(u32, String, String)>,
    /// When this window began: none before the first line.
    started: Option<i64>,
    all: usize,
    each: BTreeMap<String, Counted>,
}

impl Journal {
    /// How long until what was dropped is said, where anything was.
    fn telling(&self, now: i64) -> Option<Duration> {
        let dropped = self.each.values().any(|counted| counted.dropped > 0);
        let left = self.started? + WINDOW - now;
        dropped.then(|| Duration::from_millis(u64::try_from(left).unwrap_or(0)))
    }

    /// The window over: a line for each agent that had some dropped, and a fresh count.
    fn roll(&mut self, now: i64) -> Vec<String> {
        let each = std::mem::take(&mut self.each);
        self.all = 0;
        self.started = Some(now);
        let dropped = each.into_iter().filter(|(_, counted)| counted.dropped > 0);
        let said = dropped.map(|(agent, Counted { dropped, .. })| {
            json!({ "level": "WARN", "message": "agent stderr dropped", "agent": agent, "dropped": dropped })
        });
        said.map(|said| format!("{said}\n")).collect()
    }

    fn out(&mut self, agent: &str, pid: u32, text: &str, now: i64, lines: &mut Vec<String>) {
        if text.trim().is_empty() {
            return;
        }
        if self.started.is_none_or(|started| now - started >= WINDOW) {
            lines.extend(self.roll(now));
        }
        let counted = self.each.entry(agent.to_owned()).or_default();
        if self.all >= LINES || counted.lines >= AGENT_LINES {
            counted.dropped += 1;
            return;
        }
        let fields =
            json!({ "level": "INFO", "message": "agent stderr", "agent": agent, "pid": pid });
        let Value::Object(fields) = fields else {
            return;
        };
        let before = lines.len();
        lines_of(&fields, &redact(text), lines);
        self.all += lines.len() - before;
        counted.lines += lines.len() - before;
    }

    /// The lines a piece of a process's makes whole.
    fn hear(&mut self, piece: Piece, now: i64) -> Vec<String> {
        let Piece {
            agent,
            pid,
            text,
            ended,
        } = piece;
        let mut lines = Vec::new();
        let was = self.held.iter().position(|(held, ..)| *held == pid);
        let was = was.and_then(|at| self.held.remove(at));
        let mut rest = was.map_or_else(String::new, |(_, _, rest)| rest) + &text;
        while let Some(end) = rest.find('\n') {
            let after = rest.split_off(end + 1);
            let line = rest[..end].strip_suffix('\r').unwrap_or(&rest[..end]);
            self.out(&agent, pid, line, now, &mut lines);
            rest = after;
        }
        // Its stderr over, its last words go now, newline or not; and a line too long to hold goes as it stands.
        if ended || rest.len() > LONGEST {
            self.out(&agent, pid, &rest, now, &mut lines);
        } else if !rest.is_empty() {
            self.held.push_back((pid, agent, rest));
            if self.held.len() > HELD
                && let Some((pid, agent, rest)) = self.held.pop_front()
            {
                self.out(&agent, pid, &rest, now, &mut lines);
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(pid: u32, text: &str) -> Piece {
        Piece {
            agent: "codex".to_owned(),
            pid,
            text: text.to_owned(),
            ended: false,
        }
    }

    fn said(lines: &[String]) -> Vec<String> {
        let read = lines.iter().map(|line| {
            let line: Value = serde_json::from_str(line).unwrap();
            line["stderr"].as_str().unwrap().to_owned()
        });
        read.collect()
    }

    #[test]
    fn each_line_is_whole_and_a_process_s_last_words_go_as_it_ends() {
        let mut journal = Journal::default();
        assert!(journal.hear(piece(1, "one"), 0).is_empty());
        let lines = journal.hear(piece(1, " more\r\n\n  \ntwo"), 0);
        assert_eq!(
            lines,
            [
                "{\"level\":\"INFO\",\"message\":\"agent stderr\",\"agent\":\"codex\",\"pid\":1,\"stderr\":\"one more\"}\n"
            ]
        );
        // Another process's words are its own.
        assert_eq!(said(&journal.hear(piece(2, "other\n"), 0)), ["other"]);
        let ended = Piece {
            ended: true,
            ..piece(1, "")
        };
        assert_eq!(said(&journal.hear(ended, 0)), ["two"]);
    }

    #[test]
    fn a_long_line_goes_in_pieces_and_the_oldest_held_makes_room() {
        let mut journal = Journal::default();
        let long = "é".repeat(6_000);
        let lines = journal.hear(piece(1, &long), 0);
        assert!(lines.len() > 2 && lines.iter().all(|line| line.len() <= WHOLE));
        assert_eq!(said(&lines).concat(), long);
        assert!(batches(&lines).iter().all(|batch| batch.len() <= WHOLE));
        let short = ["a\n".to_owned(), "b\n".to_owned()];
        assert_eq!(batches(&short), ["a\nb\n"]);
        for pid in 0..u32::try_from(HELD).unwrap() {
            assert!(journal.hear(piece(100 + pid, "begun"), 0).is_empty());
        }
        let lines = journal.hear(piece(9, "begun too"), 0);
        assert!(lines[0].contains("\"pid\":100") && lines.len() == 1);
    }

    #[test]
    fn what_is_past_its_share_is_dropped_and_said_once_the_window_is_over() {
        let mut journal = Journal::default();
        let many = "line\n".repeat(AGENT_LINES + 7);
        assert_eq!(journal.hear(piece(1, &many), 1_000).len(), AGENT_LINES);
        assert_eq!(journal.telling(11_000), Some(Duration::from_secs(20)));
        let others: usize = ["claude", "opencode"]
            .map(|agent| {
                let piece = Piece {
                    agent: agent.to_owned(),
                    ..piece(2, &many)
                };
                journal.hear(piece, 2_000).len()
            })
            .iter()
            .sum();
        assert_eq!(others, LINES - AGENT_LINES);
        let dropped = journal.hear(piece(1, "again\n"), 31_000);
        let codex =
            r#"{"level":"WARN","message":"agent stderr dropped","agent":"codex","dropped":7}"#;
        assert!(dropped.contains(&format!("{codex}\n")), "{dropped:?}");
        assert!(dropped.last().unwrap().contains("again"));
        assert_eq!(journal.telling(31_000), None);
    }
}
