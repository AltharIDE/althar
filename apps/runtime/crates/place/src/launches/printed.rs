//! What a command left running prints, as it is read (packages/runtime/src/workspace/launches/leftRunning.ts): the end of
//! it alone is kept, where it answers once it says, and the line that says why it ended.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex};

use althar_kit::js::{self, Decoder, patterns};
use tokio::io::AsyncReadExt as _;
use tokio::process::ChildStdout;

use super::launch::locked;

/// How much of the end of what a command prints is kept, in JavaScript's units: what is read for where it answers and how
/// it ended.
const TAIL: usize = 16_384;

patterns! {
    /// A terminal's colours.
    COLOURS = new(r"\x1b\[[0-9;?]*[A-Za-z]");
    /// An address on this machine.
    LOCAL = new(r#"\bhttps?:\/\/(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]|[\w-]+\.localhost)(?::\d{2,5})?(?:\/[^\s'"`<>)\]]*)?"#);
    /// One of every address of this machine, which a browser can't open.
    EVERY = new(r"\/\/(?:0\.0\.0\.0|\[::\])");
    /// What ends a sentence, not an address.
    STOPS = new(r"[.,;:]+$");
    /// How a command ended, as Claude Code writes it at the end.
    EXITED = new(r"\[exited with code (-?\d+)\]\s*$");
    /// Table rules and box characters, sizes and the like: a build's report, which says nothing of why a run ended.
    NOISE = new(r"[│┃├┤┌┐└┘─━╭╮╰╯]|\b\d[\d,.]*\s?(?:kB|KB|MB|GB)\b|\bgzip:|^[-=*#~\s]{3,}$");
    ERRORISH = any_case(r"\b(?:errors?|err!|fatal|failed|failure|exception|panic|traceback|segfault|aborted|killed|cannot|can't|couldn't|not found|no such|refused|denied|timed out|EADDRINUSE|ENOENT|EACCES)\b");
    /// "0 errors", "0 failed": a summary that says it went well.
    WELL = any_case(r"\b0 (?:errors?|failed|failures?)\b");
}

/// How many of the last lines are looked at for why a run ended.
const LINES_READ: usize = 40;
/// How long the line that says it may be.
const LINE_MAX: usize = 200;

/// What a command printed, its end alone: however much it prints, no more than twice [`TAIL`] and what came last is held.
#[derive(Clone, Debug, Default)]
pub struct Printed {
    text: String,
    /// How long `text` is, in JavaScript's units.
    units: usize,
}

impl Printed {
    /// What it printed, with more on the end.
    pub fn add(&mut self, more: &str) {
        self.text.push_str(more);
        self.units += js::length(more);
        // Cut only once there is as much again, so a command that prints a little at a time isn't counted anew each time.
        if self.units > 2 * TAIL {
            self.text = js::slice_last(&self.text, TAIL);
            self.units = TAIL;
        }
    }

    /// The end of it, as much as is kept.
    pub fn text(&self) -> String {
        js::slice_last(&self.text, TAIL)
    }

    /// The end of it, to read: without its colours, and from its first whole line where only the end was kept.
    pub fn readable(&self) -> String {
        readable(&self.text())
    }
}

/// What a terminal shows, without its colours.
pub fn uncoloured(text: &str) -> String {
    COLOURS.replace_all(text, "")
}

/// What a command printed, to read: without its colours, and from its first whole line where only the end was kept.
pub fn readable(printed: &str) -> String {
    if js::length(printed) < TAIL {
        return uncoloured(printed);
    }
    uncoloured(printed.split_once('\n').map_or(printed, |(_, rest)| rest))
}

/// Where a command serves, as its output says: the first address on this machine it prints, as a browser opens it. A server
/// that prints none, or holds its output back, never says.
pub fn serving_at(output: &str) -> Option<String> {
    let shown = uncoloured(output);
    let (from, to) = LOCAL.find(&shown)?;
    let found = shown.get(from..to)?;
    let opened = match EVERY.find(found) {
        Some((from, to)) => format!("{}//localhost{}", &found[..from], &found[to..]),
        None => found.to_owned(),
    };
    Some(STOPS.without_first(&opened))
}

/// How a command ended, where its output says, as Claude Code writes it at the end.
pub fn exit_code_in(output: &str) -> Option<i64> {
    let [_, code] = EXITED.exec::<2>(output)?;
    code?.parse().ok()
}

/// The line that says why a run ended, from what it printed and its stderr: the last that looks like an error, however much
/// noise comes after it; else, for one that failed, the last line its stderr printed; else, for one that ended well, its
/// last line. A line of a build's report or a table is never it. Where nothing says, none: no line is better than a
/// misleading one.
pub fn ending_line(printed: &str, code: Option<i64>, stderr: &str) -> Option<String> {
    let last = |text: &str, looks: fn(&str) -> bool| {
        let text = uncoloured(text);
        let lines = text.split('\n').map(js::trim).rev();
        let said = lines.filter(|line| !line.is_empty() && !NOISE.test(line));
        said.take(LINES_READ)
            .find(|line| looks(line))
            .map(str::to_owned)
    };
    let any = |_: &str| true;
    // One that ended well has no error to find: a warning earlier must not sit beside a calm "exited 0".
    let found = if code == Some(0) {
        last(printed, any)
    } else {
        let error = |line: &str| ERRORISH.test(line) && !WELL.test(line);
        last(&format!("{printed}\n{stderr}"), error)
            .or_else(|| code.and_then(|_| last(stderr, any)))
    }?;
    Some(if js::length(&found) > LINE_MAX {
        format!("{}…", js::slice_to(&found, LINE_MAX - 1))
    } else {
        found
    })
}

/// The end of a file, or nothing where it can't be read. It waits on the disk.
pub fn tail_of(path: &Path) -> String {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let kept = size.min(TAIL as u64);
        file.seek(SeekFrom::Start(size - kept))?;
        let mut bytes = Vec::with_capacity(TAIL);
        file.take(kept).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    read().map_or_else(
        |_| String::new(),
        |bytes| String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// Reads what a run prints as it comes, so it never waits on a full pipe; the end of it alone is kept.
pub(crate) async fn read_output(mut from: ChildStdout, printed: Arc<Mutex<Printed>>) {
    let mut buffer = vec![0; 16 * 1024];
    let mut decoder = Decoder::default();
    while let Ok(count @ 1..) = from.read(&mut buffer).await {
        let text = decoder.read(&buffer[..count]);
        locked(&printed).add(&text);
    }
    let rest = decoder.end();
    locked(&printed).add(&rest);
}
