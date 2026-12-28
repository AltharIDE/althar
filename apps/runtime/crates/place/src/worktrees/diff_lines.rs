//! A diff's text as its lines (packages/runtime/src/workspace/worktrees/diffs.ts): in hunks, with their line numbers, and
//! the stretch of a changed line that differs marked.

use althar_kit::js::{self, patterns};
use althar_wire::generated::{
    DiffLine, DiffLineAdded, DiffLineContext, DiffLineHunk, DiffLineRemoved,
};
use althar_wire::wire::Float;

/// How many lines a file's diff shows before it is cut short.
pub const LINES_SHOWN: usize = 4_000;
/// How many lines a diff that holds its whole file, the unchanged lines too, may have: the window folds those away and opens
/// them in place. A longer one is read in hunks instead, so its changes are never lost behind its context.
pub const WHOLE_LINES: usize = 20_000;

patterns! {
    HUNK = new(r"^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$");
}

/// A file's lines, and whether they were cut short.
#[derive(Clone, Debug, PartialEq)]
pub struct Lines {
    pub lines: Vec<DiffLine>,
    pub truncated: bool,
}

/// Marks what differs between a removed line and the added line that took its place: the stretch between what they share at
/// either end, when they share enough for the mark to help.
pub fn changed_stretch(removed: &str, added: &str) -> (Option<String>, Option<String>) {
    let was: Vec<u16> = removed.encode_utf16().collect();
    let now: Vec<u16> = added.encode_utf16().collect();
    let shared = was.len().min(now.len());
    let mut start = was.iter().zip(&now).take_while(|(a, b)| a == b).count();
    let ends = was.iter().rev().zip(now.iter().rev());
    let mut end = ends
        .take(shared - start)
        .take_while(|(a, b)| a == b)
        .count();
    let unit = |line: &[u16], at: Option<usize>| at.and_then(|at| line.get(at).copied());
    let word = |unit: Option<u16>| {
        unit.and_then(|unit| u8::try_from(unit).ok())
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    };
    // Whole words: `100` to `250` marks both numbers, not the `10` and `25` before a shared `0`.
    while start > 0
        && word(unit(&was, Some(start - 1)))
        && (word(unit(&was, Some(start))) || word(unit(&now, Some(start))))
    {
        start -= 1;
    }
    while end > 0
        && word(unit(&was, Some(was.len() - end)))
        && (word(unit(&was, (was.len() - end).checked_sub(1)))
            || word(unit(&now, (now.len() - end).checked_sub(1))))
    {
        end -= 1;
    }
    // Lines that share little are simply different: marking nearly all of them helps nobody.
    if ((start + end) as f64) < was.len().max(now.len()) as f64 * 0.3 {
        return (None, None);
    }
    // JavaScript cuts between the halves of a character of two units, which no text here can hold: the whole of it is marked.
    let half = |unit: Option<u16>, halves: std::ops::Range<u16>| {
        unit.is_some_and(|unit| halves.contains(&unit))
    };
    if start > 0 && half(unit(&was, Some(start - 1)), 0xD800..0xDC00) {
        start -= 1;
    }
    if end > 0 && half(unit(&was, Some(was.len() - end)), 0xDC00..0xE000) {
        end -= 1;
    }
    let stretch = |line: &[u16]| {
        let text = String::from_utf16_lossy(line.get(start..line.len() - end).unwrap_or_default());
        (!js::trim(&text).is_empty()).then_some(text)
    };
    (stretch(&was), stretch(&now))
}

/// The lines read so far, and the run of removed lines, and of the added ones after it, to be paired up.
#[derive(Default)]
struct Reading {
    lines: Vec<DiffLine>,
    removed: Vec<usize>,
    added: Vec<usize>,
}

impl Reading {
    fn pair(&mut self) {
        let removed = std::mem::take(&mut self.removed);
        for (was, is) in removed.into_iter().zip(std::mem::take(&mut self.added)) {
            // An added line of a pair always comes after the removed one it took the place of.
            let Some((before, after)) = self.lines.split_at_mut_checked(is) else {
                continue;
            };
            let (Some(DiffLine::Removed(was)), Some(DiffLine::Added(is))) =
                (before.get_mut(was), after.first_mut())
            else {
                continue;
            };
            let (marked, now) = changed_stretch(&was.text, &is.text);
            was.changed = marked.map(|stretch| vec![stretch]);
            is.changed = now.map(|stretch| vec![stretch]);
        }
    }

    fn done(mut self, truncated: bool) -> Lines {
        self.pair();
        Lines {
            lines: self.lines,
            truncated,
        }
    }
}

/// A unified diff's lines, in hunks with their line numbers; a run of removed lines and the added ones after it paired up
/// and marked. Cut short at `limit` lines.
pub fn parse_diff(text: &str, limit: usize) -> Lines {
    let mut reading = Reading::default();
    let (mut old, mut now) = (0.0, 0.0);
    let mut in_hunk = false;
    for raw in text.split('\n') {
        if reading.lines.len() >= limit {
            return reading.done(true);
        }
        if let Some([_, was, is]) = HUNK.exec(raw) {
            reading.pair();
            let number = |said: Option<&str>| said.and_then(|said| said.parse().ok());
            old = number(was).unwrap_or(0.0);
            now = number(is).unwrap_or(0.0);
            in_hunk = true;
            reading.lines.push(DiffLine::Hunk(DiffLineHunk {
                text: raw.to_owned(),
                ..Default::default()
            }));
            continue;
        }
        // `\ No newline at end of file`, and the empty line after the last newline, are no lines of the file.
        let Some(line) = raw.get(1..).filter(|_| in_hunk && !raw.starts_with('\\')) else {
            in_hunk &= raw.is_empty() || raw.starts_with('\\');
            continue;
        };
        let text = line.to_owned();
        match raw.as_bytes().first() {
            Some(b'+') => {
                reading.added.push(reading.lines.len());
                reading.lines.push(DiffLine::Added(DiffLineAdded {
                    new: Float(now),
                    text,
                    ..Default::default()
                }));
                now += 1.0;
            }
            Some(b'-') => {
                if !reading.added.is_empty() {
                    reading.pair();
                }
                reading.removed.push(reading.lines.len());
                reading.lines.push(DiffLine::Removed(DiffLineRemoved {
                    old: Float(old),
                    text,
                    ..Default::default()
                }));
                old += 1.0;
            }
            Some(b' ') => {
                reading.pair();
                reading.lines.push(unchanged(old, now, text));
                old += 1.0;
                now += 1.0;
            }
            _ => in_hunk = false,
        }
    }
    reading.done(false)
}

fn unchanged(old: f64, new: f64, text: String) -> DiffLine {
    DiffLine::Context(DiffLineContext {
        old: Float(old),
        new: Float(new),
        text,
        ..Default::default()
    })
}

/// A file's text as the lines of a diff that changed none of them, the first [`WHOLE_LINES`] of it.
pub fn unchanged_lines(text: &str) -> Lines {
    let count = lines_in(text);
    let shown = text.split('\n').take(count.min(WHOLE_LINES)).zip(1_u32..);
    Lines {
        lines: shown
            .map(|(line, at)| unchanged(f64::from(at), f64::from(at), line.to_owned()))
            .collect(),
        truncated: count > WHOLE_LINES,
    }
}

/// How many lines a text has: its newlines, and one more for a last line without one.
pub fn lines_in(text: &str) -> usize {
    match text {
        "" => 0,
        text => text.split('\n').count() - usize::from(text.ends_with('\n')),
    }
}
