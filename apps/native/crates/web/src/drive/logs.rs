//! What the page said, and what failed: a page's log of console messages and failed requests, read after a point,
//! said in words, and told in a line of trouble. Ports the "What the page said, and what failed" part of
//! `apps/desktop/src/main/browser/drive.ts`.

use crate::picked::{cut, units};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    Console,
    Network,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Error,
    Warning,
    Info,
    Debug,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    /// Counts up from 1 for the page's life, across its navigations.
    pub n: u64,
    pub kind: LogKind,
    pub level: LogLevel,
    pub text: String,
}

/// Which entries a read wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    All,
    Console,
    Network,
}

const LONGEST_ENTRY: usize = 400;

/// The log's capacity when none is given.
pub const CAPACITY: usize = 500;
/// How many entries a read gives when no more is asked.
pub const MOST_READ: usize = 100;

fn level_of(level: &str) -> LogLevel {
    match level {
        "warn" | "warning" => LogLevel::Warning,
        "error" => LogLevel::Error,
        "debug" => LogLevel::Debug,
        _ => LogLevel::Info,
    }
}

fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if units(&line) > LONGEST_ENTRY {
        format!("{}…", cut(&line, LONGEST_ENTRY - 1))
    } else {
        line
    }
}

/// A page's log.
#[derive(Debug, Clone)]
pub struct Logs {
    capacity: usize,
    entries: Vec<LogEntry>,
    last: u64,
}

/// A page's log; `from` carries on the count of a page that went to sleep, so a mark an agent holds still reads on.
pub fn logs_of(capacity: usize, from: u64) -> Logs {
    Logs {
        capacity,
        entries: Vec::new(),
        last: from,
    }
}

impl Logs {
    /// Keeps one more; the oldest past the capacity goes. Returns its number.
    pub fn add(&mut self, kind: LogKind, level: &str, text: &str) -> u64 {
        self.last += 1;
        self.entries.push(LogEntry {
            n: self.last,
            kind,
            level: level_of(level),
            text: one_line(text),
        });
        if self.entries.len() > self.capacity {
            let drop = self.entries.len() - self.capacity;
            self.entries.drain(..drop);
        }
        self.last
    }

    /// The number of the last entry, or 0 before any.
    pub fn mark(&self) -> u64 {
        self.last
    }

    /// The entries kept.
    pub fn all(&self) -> &[LogEntry] {
        &self.entries
    }
}

/// What a read of the log found: the entries after a point, at most `max`, and where to read from next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRead {
    pub entries: Vec<LogEntry>,
    pub next: u64,
    /// How many more there are after these.
    pub more: usize,
    /// Whether entries after the point were dropped as the log filled.
    pub lost: bool,
}

pub fn read_logs(logs: &Logs, since: u64, kind: Which, max: usize) -> LogRead {
    let all = logs.all();
    let after: Vec<&LogEntry> = all
        .iter()
        .filter(|entry| {
            entry.n > since
                && match kind {
                    Which::All => true,
                    Which::Console => entry.kind == LogKind::Console,
                    Which::Network => entry.kind == LogKind::Network,
                }
        })
        .collect();
    let shown: Vec<LogEntry> = after
        .iter()
        .take(max)
        .map(|entry| (*entry).clone())
        .collect();
    let lost = all.first().is_some_and(|first| first.n > since + 1);
    let next = match shown.last() {
        // Past what was shown, the next read goes on from the last one shown; with nothing shown, from the end.
        Some(last) if after.len() > max => last.n,
        _ => logs.mark(),
    };
    LogRead {
        more: after.len() - shown.len(),
        entries: shown,
        next,
        lost,
    }
}

fn level_word(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Error => "error",
        LogLevel::Warning => "warn ",
        LogLevel::Info => "info ",
        LogLevel::Debug => "debug",
    }
}

pub fn log_words(read: &LogRead, since: u64, kind: Which) -> String {
    let what = match kind {
        Which::All => "Console messages and failed requests",
        Which::Console => "Console messages",
        Which::Network => "Failed requests",
    };
    if read.entries.is_empty() {
        return format!(
            "{what}: nothing new since {since}. Log mark: {}.",
            read.next
        );
    }
    let of = if read.more > 0 {
        format!(" of {}", read.entries.len() + read.more)
    } else {
        String::new()
    };
    let mut lines = vec![format!(
        "{what} since {since} ({}{of}):",
        read.entries.len()
    )];
    if read.lost {
        lines.push("(Older entries were dropped as the log filled.)".to_string());
    }
    for entry in &read.entries {
        let kind = if entry.kind == LogKind::Network {
            "network"
        } else {
            "console"
        };
        lines.push(format!(
            "[{}] {kind} {} {}",
            entry.n,
            level_word(entry.level),
            entry.text
        ));
    }
    lines.push(if read.more > 0 {
        format!(
            "Read on from {} for the other {}. Log mark: {}.",
            read.next, read.more, read.next
        )
    } else {
        format!("Log mark: {}.", read.next)
    });
    lines.join("\n")
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// One line saying what went wrong in the page after a point, or `""` where nothing did: the lead then reads it with page_logs.
pub fn trouble_since(logs: &Logs, since: u64) -> String {
    let (mut errors, mut warnings, mut failures) = (0, 0, 0);
    for entry in logs.all() {
        if entry.n <= since {
            continue;
        }
        if entry.kind == LogKind::Network {
            failures += 1;
        } else if entry.level == LogLevel::Error {
            errors += 1;
        } else if entry.level == LogLevel::Warning {
            warnings += 1;
        }
    }
    let mut parts = Vec::new();
    if errors > 0 {
        parts.push(count(errors, "console error"));
    }
    if warnings > 0 {
        parts.push(count(warnings, "console warning"));
    }
    if failures > 0 {
        parts.push(count(failures, "failed request"));
    }
    if parts.is_empty() {
        return String::new();
    }
    let them = if errors + warnings + failures == 1 {
        "it"
    } else {
        "them"
    };
    format!(
        "Meanwhile: {}. page_logs with since {since} reads {them}.",
        parts.join(", ")
    )
}
