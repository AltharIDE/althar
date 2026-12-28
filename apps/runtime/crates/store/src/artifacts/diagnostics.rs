//! What a failed command printed, kept short on its item with its status (packages/runtime/src/store/artifacts/
//! diagnostics.ts; docs/architecture/07), so an agent that takes the task over after a restart or a switch reads in its
//! brief what failed, not only that it did. It is what the tool reported, not why it failed. The whole output is the item's
//! artifact; this is a bounded excerpt, with what looks like a credential taken out first.

use althar_kit::js::{self, patterns};
use althar_record::json::Json;

use crate::redact::redact;

/// How much of what a failed command printed is kept: its start and its end, where the failure usually is.
pub const DIAGNOSTIC_KEPT: usize = 4_000;
const HEAD: usize = 1_000;
const LEFT_OUT: &str = "\n[…]\n";

/// How much of a long output is read for credentials: far more than is kept, from its start and its end.
const READ_HEAD: usize = 16 * 1024;
const READ_TAIL: usize = 48 * 1024;

patterns! {
    // A command that reads files or the environment: what it prints is what it read, not a failure's output. At the start of
    // a command, or after `;`, `&&`, `||` or `xargs`; one a pipe feeds reads what came before it, as `bun test | tail -50`
    // does, and is kept. `env` reads the environment only on its own: `env CI=1 bun test` runs a command.
    READS = any_case(r"(?:^|[;&(`]|\|\||\bxargs)\s*(?:sudo\s+)?(?:(?:cat|head|tail|less|more|sed|awk|grep|rg|base64|xxd|od|strings|printenv)(?:\s|$)|env\s*(?:$|[|;&>]))|\.env\b|PRIVATE KEY");
    // Terminal styling isn't text.
    STYLING = new(r"\x1b\[[0-9;?]*[A-Za-z]");
}

/// What a failed command printed, in short.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub text: String,
    /// Its middle was left out, to keep it within [`DIAGNOSTIC_KEPT`].
    pub truncated: bool,
    /// Something that looked like a credential was taken out.
    pub redacted: bool,
}

impl From<Diagnostic> for Json {
    fn from(said: Diagnostic) -> Self {
        althar_record::fields! {
            "text" => said.text,
            "truncated" => said.truncated,
            "redacted" => said.redacted,
        }
    }
}

/// The output fields of what came back, by name: never a whole object, which may hold a file's contents.
pub fn printed_fields(raw_output: Option<&Json>) -> Vec<&str> {
    match raw_output {
        Some(Json::Text(text)) => vec![text],
        Some(fields) => ["stdout", "stderr", "output", "error", "message"]
            .into_iter()
            .filter_map(|key| fields.text_of(key))
            .collect(),
        None => Vec::new(),
    }
}

fn exit_field(raw_output: Option<&Json>) -> Option<f64> {
    let given = |name| raw_output?.get(name).filter(|one| **one != Json::Null);
    match given("exitCode").or_else(|| given("exit_code")) {
        Some(Json::Number(exit)) => Some(*exit),
        _ => None,
    }
}

/// A failed command, as its call says it.
#[derive(Clone, Copy, Debug)]
pub struct Failed<'a> {
    pub command: Option<&'a str>,
    /// What it printed, as the terminal or the tool's own words gave it.
    pub printed: &'a str,
    /// What the tool said of how it failed, beside its output.
    pub error: Option<&'a str>,
    pub exit: Option<f64>,
    pub raw_output: Option<&'a Json>,
}

/// A failed command's diagnostic: what it printed (or, where the agent sent none of it as output, the output fields of what
/// came back), what the tool said of the failure, and its exit code. None for a command that reads files, or one that said
/// nothing.
pub fn diagnostic_of(failed: &Failed<'_>) -> Option<Diagnostic> {
    if failed.command.is_some_and(|command| READS.test(command)) {
        return None;
    }
    let printed = if failed.printed.is_empty() {
        printed_fields(failed.raw_output)
    } else {
        vec![failed.printed]
    };
    let said: Vec<String> = (printed.into_iter().chain(failed.error))
        .map(|part| js::trim(&STYLING.replace_all(part, "")).to_owned())
        .filter(|part| !part.is_empty())
        .collect();
    // What one part says again of another is said once.
    let again = |at: usize, part: &String| {
        let others = said.iter().enumerate().filter(|(by, _)| *by != at);
        others
            .into_iter()
            .any(|(by, other)| other.contains(part.as_str()) && (other != part || by < at))
    };
    let mut parts: Vec<String> = (said.iter().enumerate())
        .filter(|(at, part)| !again(*at, part))
        .map(|(_, part)| part.clone())
        .collect();
    if let Some(exit) = failed.exit.or_else(|| exit_field(failed.raw_output)) {
        parts.push(format!("exit code: {}", Json::Number(exit).text()));
    }
    let whole = parts.join("\n");
    if whole.is_empty() {
        return None;
    }
    // Credentials are taken out before it is cut to size, so none is left half there at a cut.
    let long = js::length(&whole) > READ_HEAD + READ_TAIL;
    let read = if long {
        around(&whole, READ_HEAD, READ_TAIL)
    } else {
        whole
    };
    let text = redact(&read);
    let over = js::length(&text) > DIAGNOSTIC_KEPT;
    let redacted = text != read;
    let text = if over {
        around(&text, HEAD, DIAGNOSTIC_KEPT - HEAD)
    } else {
        text
    };
    Some(Diagnostic {
        text,
        truncated: long || over,
        redacted,
    })
}

/// The start and the end of a text, its middle said to be left out.
fn around(text: &str, head: usize, tail: usize) -> String {
    let (start, end) = (js::slice_to(text, head), js::slice_last(text, tail));
    format!("{start}{LEFT_OUT}{end}")
}

/// A diagnostic as an item keeps it; none where it keeps none.
pub fn diagnostic_in(kept: Option<&Json>) -> Option<Diagnostic> {
    let kept = kept?;
    let text = kept.text_of("text").filter(|text| !text.is_empty())?;
    let is = |name| kept.get(name) == Some(&Json::Bool(true));
    Some(Diagnostic {
        text: text.to_owned(),
        truncated: is("truncated"),
        redacted: is("redacted"),
    })
}
