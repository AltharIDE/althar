//! Why an agent couldn't start, or couldn't be reached, in the few classes a person can act on (DEV-196), read from what
//! the agent or the system said: a spawn's error, what the agent wrote before it stopped, or a request it refused.
//! Anything else is no class here, and its own first error line says it.

use althar_kit::js::{self, patterns};
use serde::Serialize;

/// Why an agent couldn't start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartFailure {
    /// It isn't on this computer.
    NotInstalled,
    /// It isn't signed in.
    SignedOut,
    /// Its sign-in was there, and no longer serves.
    SignInEnded,
    /// The network is in the way.
    Unreachable,
    /// Its program and what drives it are different versions.
    VersionMismatch,
    /// A part of it is missing.
    Incomplete,
    /// It crashed on the way.
    Crashed,
}

patterns! {
    /// A command that isn't there: Node's spawn error, a shell's, or Windows' own.
    NOT_INSTALLED = any_case(r"\bspawn \S+ ENOENT\b|\bENOENT\b.{0,40}\bspawn\b|command not found|is not recognized as an internal or external command");
    /// A sign-in that was there and no longer serves. Said before a plain sign-in is looked for, as each also reads as one.
    /// A bare "sign in again" isn't one: Claude Code says it with no sign-in at all.
    ENDED = any_case(r"\b(?:o?auth |access |refresh )?token (?:has |is |was |been )*(?:expired|revoked|already used)|\b(?:login|sign[- ]?in|session) (?:has )?(?:expired|ended)|reached its time limit|could not be refreshed|\bsign in with [\w ]{1,20} again\b|\breconnect [\w ]{1,40} to continue|re-?authenticate");
    /// No sign-in at all, in the words agents say it. A 401 only as a status an agent's request got, never a bare number or
    /// "unauthorized" alone, which a tool or a server it runs says of its own sign-in as often.
    SIGNED_OUT = any_case(r"auth(?:entication)? required|not (?:logged|signed) in|please (?:log|sign) ?in|(?:log|sign) ?in to continue|please run \/login|\b(?:status|error|code|http\/[\d.]+)\W{0,3}401\b|invalid api key|no api key|not authenticated|missing (?:api key|credentials)");
    /// A program refusing what it was started with, as a version older or newer than what drives it does: an option, a
    /// command or an argument it doesn't know, in the words of each agent's own command-line parser, and the agents' own.
    MISMATCH = any_case(r"\bunknown (?:option|flag|command|subcommand|argument)s?\b|\bunexpected argument\b|\bunrecognized (?:subcommand|argument|option|flag)s?\b|\bno such (?:option|command)\b|\bunmatched argument\b|\btoo old to\b|\brequires? (?:a )?newer (?:version|release)\b|\bversion mismatch\b|\bunsupported (?:acp |protocol )+version\b|\bprotocol version\b.{0,40}\bnot supported\b|\bincompatible (?:version|protocol)\b|\bown program is version \S+, and its adapter needs\b");
    /// An agent saying it is too old for what drives it.
    TOO_OLD = any_case(r"\b(?:is|are) too old to\b");
    /// A program that comes with an agent's adapter, missing.
    INCOMPLETE = any_case(r"\bnative (?:cli )?binary (?:for \S+ )?not found\b|\bnative binary not found\b|\bthe claude cli is missing\b|\bmissing optional dependency\b|without --omit=optional|\bown program for this computer\b.{0,80}\bis missing\b");
    /// An adapter whose agent stopped under it while it started, and a signal or a crash, said by any.
    CRASHED = any_case(r"\bprocess exited (?:unexpectedly|with code -?\d+)|\bexited unexpectedly\b|\bterminated by signal\b|\bkilled by signal\b|\bSIG(?:KILL|SEGV|ABRT|BUS|ILL)\b|\bsegmentation fault\b|\bquery closed before response received\b|\bpanicked at\b");
    /// A spawn the adapter made of its agent's command, the one "isn't installed" an agent that started can still say.
    SPAWN_MISSING = any_case(r"\bspawn \S+ ENOENT\b|\bENOENT\b.{0,40}\bspawn\b");
    /// A line about something the agent runs rather than the agent: an MCP server, a hook, a plugin. Its sign-in, its
    /// command or its network is its own, never the agent's class, whatever its words.
    ASIDE = any_case(r"\bmcp\b|\bhooks?\b|\bplugins?\b");
    /// The network in the way: a name that can't be looked up, nothing answering, or the agent waiting for a connection. A
    /// connection that dropped mid-way isn't: the agent reached its servers, and its own words say what happened.
    UNREACHABLE = any_case(r"\bENOTFOUND\b|\bEAI_AGAIN\b|\bECONNREFUSED\b|\bETIMEDOUT\b|\bENETUNREACH\b|\bEHOSTUNREACH\b|getaddrinfo|(?:can'?t|could not|cannot|unable to) reach|cannot connect|unable to connect|could not connect|failed to connect|error sending request|dns error|waiting for network|network (?:is )?unreachable|no internet route|connection refused");
    /// What looks like an error, among an agent's lines.
    ERRORISH = any_case(r"\b(?:error|fatal|failed|failure|cannot|can'?t|couldn'?t|unable|refused|denied|invalid|not found|exception|panic)\b");
    /// Terminal colours and the like, which mean nothing in a line of the window.
    ESCAPES = new(r"\u001b\[[0-9;]*[A-Za-z]");
    /// A stack trace's frame.
    FRAME = new(r"^\s*at\s");
    NUMBERED = any_case(r"^line \d+\b");
    /// That a line is an error, before what it says of it.
    OPENING = any_case(r"^(?:\w*error|fatal|panic)\s*:?\s*");
}

/// What is known of how an agent came to say what is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// The failure table classed a request it refused as its sign-in's: signed out, unless the words say it ended.
    pub auth_required: bool,
    /// Its process ran, and wrote this before it stopped: then only the adapter's own spawn of the agent's command, not a
    /// shell's "command not found", says it isn't installed, as that is a hook's or a tool's.
    pub started: bool,
}

/// Which of the classes `said` is, or none of them. Lines about an MCP server, a hook or a plugin name no class.
pub fn start_failure_of(said: &str, told: Told) -> Option<StartFailure> {
    // The agent saying it is too old is about itself, whatever it is too old for.
    if TOO_OLD.test(said) {
        return Some(StartFailure::VersionMismatch);
    }
    if !told.auth_required && ASIDE.test(said) {
        return None;
    }
    let missing = if told.started {
        &SPAWN_MISSING
    } else {
        &NOT_INSTALLED
    };
    // A mismatch after the sign-in: a program that stopped for its sign-in says so as it stops, and it is the sign-in to
    // put right.
    if INCOMPLETE.test(said) {
        Some(StartFailure::Incomplete)
    } else if missing.test(said) {
        Some(StartFailure::NotInstalled)
    } else if ENDED.test(said) {
        Some(StartFailure::SignInEnded)
    } else if told.auth_required || SIGNED_OUT.test(said) {
        Some(StartFailure::SignedOut)
    } else if MISMATCH.test(said) {
        Some(StartFailure::VersionMismatch)
    } else if UNREACHABLE.test(said) {
        Some(StartFailure::Unreachable)
    } else if CRASHED.test(said) {
        Some(StartFailure::Crashed)
    } else {
        None
    }
}

/// A text without its terminal colours.
pub(super) fn plain(text: &str) -> String {
    ESCAPES.replace_all(text, "")
}

/// A line of what an agent wrote, and whether it details the one before: indented under it, `line N:`, or after one ending
/// in `:`.
struct Line {
    text: String,
    detail: bool,
}

/// An agent's lines, past terminal colours, blank lines and a stack trace's frames.
fn lines_of(output: &str) -> Vec<Line> {
    let output = plain(output);
    let mut lines: Vec<Line> = Vec::new();
    for line in output.split('\n') {
        let text = js::trim(line);
        if text.is_empty() || FRAME.test(line) {
            continue;
        }
        let detail = lines.last().is_some_and(|before| {
            line.starts_with(js::is_space) || NUMBERED.test(text) || before.text.ends_with(':')
        });
        lines.push(Line {
            text: text.to_owned(),
            detail,
        });
    }
    lines
}

/// Whether a line reads as an error, and says more than that it is one.
fn reads(line: &Line) -> bool {
    ERRORISH.test(&line.text) && !OPENING.without_first(&line.text).is_empty()
}

/// The line at `at`, with the one under it that says what to put right, where there is one: `Error: invalid config: line
/// 4: unknown key "modle"`.
fn with_detail(lines: &[Line], at: usize) -> String {
    let Some(line) = lines.get(at) else {
        return String::new();
    };
    match lines.get(at + 1) {
        Some(next) if next.detail && line.text.ends_with(':') => {
            format!("{} {}", line.text, next.text)
        }
        Some(next) if next.detail => format!("{}: {}", line.text, next.text),
        _ => line.text.clone(),
    }
}

/// An agent's last line, which usually says why; empty where it wrote nothing.
fn last(lines: Vec<Line>) -> String {
    lines
        .into_iter()
        .next_back()
        .map_or_else(String::new, |line| line.text)
}

/// The agent's own first error line, from what it wrote: the first that reads as an error, past a stack trace's frames,
/// with the line under it that details it; else its last line. For one answer it gave, such as a refused request.
pub fn first_error_line(output: &str) -> String {
    let lines = lines_of(output);
    match lines.iter().position(|line| !line.detail && reads(line)) {
        Some(at) => with_detail(&lines, at),
        None => last(lines),
    }
}

/// How many of its last lines an agent that stopped is read for why.
const CLOSING: usize = 3;

/// Why an agent that stopped stopped, from all it wrote while it ran: the last line among its last few that reads as an
/// error, with its detail, else its last line. Not its first: what an MCP server, a hook or a retry wrote on the way
/// rarely says why it stopped.
pub fn closing_error_line(output: &str) -> String {
    let lines = lines_of(output);
    let from = lines.len().saturating_sub(CLOSING);
    let found = (from..lines.len()).rev().find(|at| {
        lines
            .get(*at)
            .is_some_and(|line| !line.detail && reads(line))
    });
    match found {
        Some(at) => with_detail(&lines, at),
        None => last(lines),
    }
}

/// Which class an agent that stopped is, from its last few lines, each read on its own, the last first: never from a line
/// further up, or one about an MCP server, a hook or a plugin, whatever the rest of what it wrote says.
pub fn closing_failure_of(output: &str) -> Option<StartFailure> {
    let told = Told {
        started: true,
        ..Told::default()
    };
    lines_of(output)
        .iter()
        .rev()
        .take(CLOSING)
        .find_map(|line| start_failure_of(&line.text, told))
}
