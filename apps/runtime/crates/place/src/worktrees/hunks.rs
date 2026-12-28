//! The hunks between two versions of a file, and where a line of the old one is in the new
//! (packages/runtime/src/workspace/worktrees/{code,taskFindings}.ts).

use althar_kit::js::patterns;

patterns! {
    HEADER = new(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@");
}

/// One hunk of a `-U0` diff: the old file's lines it replaces, and the new file's it puts there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: i64,
    pub old_count: i64,
    pub new_start: i64,
    pub new_count: i64,
}

/// The hunks of a unified diff, as their headers say; a count left out is one, as git leaves it out.
pub fn hunks_of(diff: &str) -> Vec<Hunk> {
    // What starts a line to JavaScript's `m`.
    let lines = diff.split(['\n', '\r', '\u{2028}', '\u{2029}']);
    let read = lines.filter_map(|line| {
        let [_, old_start, old_count, new_start, new_count] = HEADER.exec(line)?;
        let number = |said: Option<&str>| said.map_or(1, |said| said.parse().unwrap_or(i64::MAX));
        Some(Hunk {
            old_start: number(old_start),
            old_count: number(old_count),
            new_start: number(new_start),
            new_count: number(new_count),
        })
    });
    read.collect()
}

/// Where a line of a file was when a message was said is now, through the diff between then and now: none where it was
/// rewritten since.
pub fn follow_line(hunks: &[Hunk], line: i64) -> Option<i64> {
    let mut offset = 0_i64;
    for hunk in hunks {
        if hunk.old_count == 0 {
            // Lines put in after it.
            if line <= hunk.old_start {
                break;
            }
        } else {
            if line < hunk.old_start {
                break;
            }
            if line < hunk.old_start.saturating_add(hunk.old_count) {
                return None;
            }
        }
        offset = offset.saturating_add(hunk.new_count.saturating_sub(hunk.old_count));
    }
    Some(line.saturating_add(offset))
}

/// A line carried from one version of a file to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Carried {
    pub line: i64,
    /// It was replaced since: this is the line of what replaced it.
    pub changed: bool,
}

/// Where a line of the old file is in the new, through the hunks between them, in order: moved by what was put in or taken
/// out above it; and where a hunk replaced it, the line of what replaced it (the one before, where it was only taken out),
/// marked as changed.
pub fn carried_line(hunks: &[Hunk], line: i64) -> Carried {
    let mut moved = 0_i64;
    for hunk in hunks {
        // A hunk that takes nothing out puts its lines after its start: a line at or above it stays put.
        let above = if hunk.old_count == 0 {
            line <= hunk.old_start
        } else {
            line < hunk.old_start
        };
        if above {
            break;
        }
        if hunk.old_count > 0 && line < hunk.old_start.saturating_add(hunk.old_count) {
            let into = (line - hunk.old_start).min(hunk.new_count.saturating_sub(1));
            let within = if hunk.new_count == 0 {
                hunk.new_start
            } else {
                hunk.new_start.saturating_add(into)
            };
            return Carried {
                line: within.max(1),
                changed: true,
            };
        }
        moved = moved.saturating_add(hunk.new_count.saturating_sub(hunk.old_count));
    }
    Carried {
        line: line.saturating_add(moved).max(1),
        changed: false,
    }
}
