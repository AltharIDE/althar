//! A command's output as it comes, and as an item keeps it once it ended (packages/runtime/src/store/artifacts/handed.ts):
//! kept to its end, cut at a line.

use althar_kit::js;
use althar_record::json::Json;

/// How much of a command's output is kept: its end, up to this many bytes, cut at a line.
pub const OUTPUT_KEPT: usize = 256 * 1024;
/// How much of it goes to a watching client while it runs: its last lines.
pub const OUTPUT_STREAMED: usize = 400;
/// How much of what a tool said of a failure is kept, beside its output.
pub const ERROR_KEPT: usize = 2_000;

/// A command's output as it comes: chunks add to it, or, where an agent says it whole each time, it is replaced. Past
/// [`OUTPUT_KEPT`] bytes it goes from its start, at a line where there is one; whole lines that go are counted, and a line
/// cut part way only once, as it ends.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    /// The item it is kept on.
    pub item_id: String,
    pub text: String,
    /// Lines from its start that weren't kept.
    pub dropped: usize,
    /// It came in chunks from the agent's terminal, rather than as the tool's own words.
    pub terminal: bool,
    pub exit: Option<f64>,
    /// What the tool said of how it ended, where it failed or was stopped: its error, not its output.
    pub error: Option<String>,
    /// It grew since a watching client was last told.
    pub changed: bool,
}

impl Output {
    pub fn of(item_id: &str) -> Self {
        Self {
            item_id: item_id.to_owned(),
            ..Self::default()
        }
    }

    /// More of it, from the agent's terminal.
    pub fn add(&mut self, chunk: &str) {
        self.terminal = true;
        self.text.push_str(chunk);
        self.trim();
    }

    /// The whole of it as it stands now.
    pub fn replace(&mut self, whole: &str) {
        self.text = unfenced(whole);
        self.dropped = 0;
        self.trim();
    }

    fn trim(&mut self) {
        self.changed = true;
        let bytes = self.text.as_bytes();
        let Some(over) = bytes
            .len()
            .checked_sub(OUTPUT_KEPT)
            .filter(|over| *over > 0)
        else {
            return;
        };
        // At the next line where one starts; otherwise, within the last line, at the next whole character.
        let line = bytes[over..].iter().position(|byte| *byte == b'\n');
        let from = match line.map(|line| over + line + 1) {
            Some(next) if next < bytes.len() => next,
            _ => (over..bytes.len())
                .find(|at| self.text.is_char_boundary(*at))
                .unwrap_or(bytes.len()),
        };
        let kept = self.text.split_off(from);
        self.dropped += self.text.matches('\n').count();
        self.text = kept;
    }

    /// Its last lines, for a client watching it run, and how many came before them.
    pub fn tail(&self) -> (String, usize) {
        let lines: Vec<&str> = self.text.split('\n').collect();
        let over = lines.len().saturating_sub(OUTPUT_STREAMED + 1);
        (lines[over..].join("\n"), self.dropped + over)
    }

    /// What an item keeps of it once it ended, beside its artifact, none where it printed nothing or there is no store.
    pub(super) fn kept(&self, artifact: Option<(&str, &str)>) -> Json {
        althar_record::fields! {
            "artifactId" => artifact.map(|(id, _)| id),
            "sha256" => artifact.map(|(_, sha256)| sha256),
            "lines" => count_lines(&self.text) as f64,
            "bytes" => self.text.len() as f64,
            "dropped" => self.dropped as f64,
            "error" => self.error.as_deref().map(|error| js::slice_to(error, ERROR_KEPT)),
        }
    }
}

/// How many lines a stretch of output holds: its newlines, and one more for a last line without one.
pub fn count_lines(text: &str) -> usize {
    let last = usize::from(!text.is_empty() && !text.ends_with('\n'));
    text.matches('\n').count() + last
}

/// Output an agent wrapped as markdown, as Claude Code does without a terminal (```` ```console … ``` ````), unwrapped.
fn unfenced(text: &str) -> String {
    let within = || {
        let (word, rest) = text.strip_prefix("```")?.split_once('\n')?;
        if !word.bytes().all(|byte| byte.is_ascii_lowercase()) {
            return None;
        }
        let rest = rest.trim_end_matches(js::is_space).strip_suffix("```")?;
        Some(rest.strip_suffix('\n').unwrap_or(rest))
    };
    match within() {
        Some(within) => format!("{within}\n"),
        None => text.to_owned(),
    }
}

/// The whole of what a command printed, where OpenCode's raw output says it: `metadata.output`.
pub fn printed_in(raw_output: &Json) -> Option<&str> {
    raw_output.get("metadata")?.text_of("output")
}

/// What OpenCode's error report says went wrong: `error`.
pub fn error_in(raw_output: &Json) -> Option<&str> {
    raw_output
        .text_of("error")
        .filter(|error| !error.is_empty())
}

/// The exit code OpenCode puts in a command's raw output: `metadata.exit`.
pub fn exit_in(raw_output: &Json) -> Option<f64> {
    match raw_output.get("metadata")?.get("exit") {
        Some(Json::Number(exit)) => Some(*exit),
        _ => None,
    }
}
