//! What git said when it failed, in a line a person can read and a log can keep (packages/runtime/src/kit/git/
//! gitSaid.ts): the subcommand, and the most telling line of what it wrote to stderr, the home folder shortened to `~`.
//! Nothing that signs Althar in reaches either (`redacted`).

use std::time::Duration;

use crate::environment::Environment;
use crate::failure::GitFailure;
use crate::js::{after_any_case, is_space, length, slice_to, trim, trim_end, trim_start};

pub use crate::redact::redacted;

/// The longest line kept of what git said, in UTF-16 units: past it, the line ends in an ellipsis.
const LONGEST: usize = 240;

/// A path, or text with paths in it, with the home folder shortened to `~`: only where it is one, whole.
pub fn home_shortened(text: &str, home: &str) -> String {
    if home.is_empty() || home == "/" {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((start, after)) = rest.split_once(home) {
        out.push_str(start);
        let ends = after.chars().next().is_none_or(|next| {
            is_space(next) || matches!(next, '/' | '\\' | '\'' | '"' | ':' | ')')
        });
        if ends {
            out.push('~');
            rest = after;
            continue;
        }
        // Not the home folder, but one whose name begins as its does: looked for again from its next character.
        let found = rest.get(start.len()..).unwrap_or("");
        let first = found.chars().next();
        out.extend(first);
        rest = found.get(first.map_or(0, char::len_utf8)..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

/// The text without the advice git ends a remote it couldn't read with, which says nothing alone.
fn without_advice(stderr: &str) -> String {
    const SAID: &str = "Could not read from remote repository.";
    let Some(at) = crate::js::find_any_case(stderr, SAID) else {
        return stderr.to_owned();
    };
    let (before, rest) = stderr.split_at_checked(at).unwrap_or((stderr, ""));
    let fatal = before
        .len()
        .checked_sub("fatal: ".len())
        .filter(|start| {
            before
                .get(*start..)
                .is_some_and(|end| end.eq_ignore_ascii_case("fatal: "))
        })
        .unwrap_or(before.len());
    let rest = trim_start(rest.get(SAID.len()..).unwrap_or(""));
    let advice = after_any_case(rest, "Please make sure you have the correct access rights")
        .and_then(|after| after_any_case(trim_start(after), "and the repository exists."))
        .map(trim_start);
    format!(
        "{}{}",
        before.get(..fatal).unwrap_or(before),
        advice.unwrap_or(rest)
    )
}

/// The line of git's stderr that says most: its first `fatal:`, else its first `error:`, else its last line before any
/// usage, without the prefix, trimmed, redacted and with the home folder as `~`. Empty where git said nothing. `home` is
/// this computer's where none is given.
pub fn git_line(stderr: &str, home: Option<&str>) -> String {
    let said = without_advice(stderr);
    let all: Vec<&str> = said
        .split('\n')
        .map(trim)
        .filter(|line| !line.is_empty())
        .collect();
    let starting = |lines: &[&str], start: &str| {
        lines
            .iter()
            .position(|line| after_any_case(line, start).is_some())
    };
    // The usage git prints after a command it couldn't run says nothing of why: what came before it does.
    let lines = match starting(&all, "usage:") {
        Some(usage) if usage > 0 => all.get(..usage).unwrap_or(&all),
        _ => &all,
    };
    let telling = starting(lines, "fatal:")
        .or_else(|| starting(lines, "error:"))
        .and_then(|at| lines.get(at))
        .or(lines.last())
        .copied()
        .unwrap_or("");
    let bare = ["fatal:", "error:", "warning:"]
        .into_iter()
        .find_map(|start| after_any_case(telling, start))
        .map_or(telling, trim_start);
    let own;
    let home = match home {
        Some(home) => home,
        None => {
            own = Environment::of_this_process()
                .home()
                .to_string_lossy()
                .into_owned();
            &own
        }
    };
    let said = home_shortened(&redacted(bare), home);
    if length(&said) > LONGEST {
        format!("{}…", trim_end(&slice_to(&said, LONGEST - 1)))
    } else {
        said
    }
}

/// The git subcommand a failure ran: `rev-parse`, `fetch`; past any `-c key=value` before it. Empty where there is none.
pub fn subcommand_of<S: AsRef<str>>(args: &[S]) -> &str {
    let mut args = args.iter().map(AsRef::as_ref);
    while let Some(arg) = args.next() {
        if matches!(arg, "-c" | "-C" | "--git-dir" | "--work-tree") {
            args.next();
        } else if !arg.starts_with('-') && !arg.contains('=') {
            return arg;
        }
    }
    ""
}

/// Seconds, for a person: `90 s`.
fn seconds(time: Duration) -> String {
    format!("{} s", (time.as_millis() + 500) / 1000)
}

/// A git failure in a line, with no full stop: `git rev-parse: gitfile does not point to a valid repository:
/// ~/…/orchy/.git`. Where git said nothing, how it ended: Althar stopping it, its time running out, a signal or its exit
/// code.
pub fn git_summary(failure: &GitFailure, home: Option<&str>) -> String {
    let command = match subcommand_of(&failure.args) {
        "" => "git".to_owned(),
        sub => format!("git {sub}"),
    };
    let said = git_line(&failure.stderr, home);
    if !said.is_empty() {
        return format!("{command}: {said}");
    }
    if let Some(reason) = failure
        .reason
        .as_deref()
        .filter(|reason| !reason.is_empty())
    {
        let reason = redacted(reason);
        return format!("{command}: {}", reason.strip_suffix('.').unwrap_or(&reason));
    }
    if let Some(time) = failure.timed_out {
        return format!("{command}: no answer in {}", seconds(time));
    }
    if let Some(signal) = failure
        .signal
        .as_deref()
        .filter(|signal| !signal.is_empty())
    {
        return format!("{command}: stopped by {signal}");
    }
    match failure.code {
        Some(code) => format!("{command}: failed with code {code}"),
        None => format!("{command}: failed"),
    }
}

/// What a log line keeps of a git failure: the command's arguments, where it ran and all it said, redacted, and its exit
/// code.
pub fn git_fields(failure: &GitFailure) -> Vec<(&'static str, String)> {
    let mut fields = vec![
        ("git_args", redacted(&failure.args.join(" "))),
        ("git_cwd", redacted(&failure.cwd.to_string_lossy())),
        ("git_stderr", redacted(&failure.stderr)),
    ];
    if let Some(code) = failure.code {
        fields.push(("git_code", code.to_string()));
    }
    fields
}
