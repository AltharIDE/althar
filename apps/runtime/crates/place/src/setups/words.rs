//! A setup in words and lines (packages/runtime/src/workspace/launches/{setups,teardowns}.ts): how its commands run as one
//! line in the person's shell, what the thread shows ran, and the end of what it printed.

use std::path::Path;

use althar_agents::registry::LaunchSpec;
use althar_kit::js;
use althar_rt_store::redact::redact;
use althar_rules::system::Platform;

use crate::launches::printed::uncoloured;
use crate::projects::setup::Recorded;

/// How many of the last lines a setup printed are kept, and at most how much of them, in JavaScript's units.
const LAST_LINES: usize = 20;
const LAST_CHARACTERS: usize = 4_000;

/// Shells a line can be given to as it is, with a login shell's flags.
const POSIX: [&str; 5] = ["sh", "bash", "zsh", "dash", "ksh"];

/// How a recorded setup's commands run as one line: each on its own, in order, stopping at the first that fails.
pub fn line_of(commands: &[String], platform: Platform) -> String {
    let windows = platform == Platform::Windows;
    let each = commands.iter().map(|command| {
        if windows {
            format!("({command})")
        } else {
            format!("(\n{command}\n) || exit $?")
        }
    });
    let each: Vec<String> = each.collect();
    each.join(if windows { " && " } else { "\n" })
}

/// What a recorded setup shows as what ran: its commands, a line each, or the files it copies where it runs none.
pub fn shown_of(recorded: &Recorded) -> String {
    if recorded.commands.is_empty() {
        format!("Copy {}", recorded.copy.join(", "))
    } else {
        recorded.commands.join("\n")
    }
}

/// How a line runs in the person's login shell, interactive, so it reads what puts their tools on their PATH (Homebrew's,
/// Bun's, nvm's) as a terminal would, with nothing to read from the person, and what it writes to stderr in the same stream
/// as the rest. The line runs in a subshell of its own, so an `exit` in it ends only that, and a login shell doesn't say
/// "logout". Its jobs aren't controlled: a bash as old as a Mac's own does so of an interactive one even with no terminal, and
/// puts the line in a process group of its own, which stopping the shell's wouldn't reach. A shell that isn't a POSIX one, such as fish, gives way to zsh on a Mac, else sh. On Windows, cmd.
pub fn shell_for(line: &str, platform: Platform, shell: Option<&str>) -> LaunchSpec {
    if platform == Platform::Windows {
        let quoted = format!("\"({line}) 2>&1\"");
        return LaunchSpec {
            verbatim: true,
            ..LaunchSpec::new("cmd.exe", ["/d", "/s", "/c", &quoted])
        };
    }
    let own = shell.filter(|shell| {
        let named = Path::new(shell).file_name().and_then(|name| name.to_str());
        shell.starts_with('/') && named.is_some_and(|name| POSIX.contains(&name))
    });
    let usual = if platform == Platform::MacOs {
        "/bin/zsh"
    } else {
        "/bin/sh"
    };
    let line = format!("exec 2>&1\nset +m\n(\n{line}\n)");
    LaunchSpec::new(own.unwrap_or(usual), ["-i", "-l", "-c", &line])
}

/// The last lines of what a command printed, without its colours or the lines a progress bar rewrote, nor what looks like a
/// credential.
pub fn last_lines_of(printed: &str) -> String {
    // Taken out before it is cut, so none is left half there at a cut.
    let printed = redact(&uncoloured(printed)).replace("\r\n", "\n");
    let mut lines: Vec<&str> = printed
        .split('\n')
        .map(|line| js::trim_end(line.rsplit('\r').next().unwrap_or(line)))
        .collect();
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    let last = lines[lines.len().saturating_sub(LAST_LINES)..].join("\n");
    if js::length(&last) > LAST_CHARACTERS {
        format!("…{}", js::slice_last(&last, LAST_CHARACTERS))
    } else {
        last
    }
}

/// How a teardown ended, for the thread to say.
#[derive(Clone, Copy, Debug)]
pub struct How {
    pub code: Option<i64>,
    pub timed_out: bool,
    pub started: bool,
}

/// What the thread says of a teardown that didn't go through, here or on the worker named (`on`): the folder goes all the
/// same.
pub fn torn_words(name: &str, ran: How, on: Option<&str>) -> String {
    let (at, there) = match on {
        Some(on) => (format!(" on {on}"), " there"),
        None => (String::new(), ""),
    };
    let how = match ran.code {
        _ if ran.timed_out => "ran out of time and was stopped".to_owned(),
        _ if !ran.started => "couldn’t start".to_owned(),
        None => "didn’t finish".to_owned(),
        Some(code) => format!("failed with exit code {code}"),
    };
    format!("{name}’s teardown{at} {how}, so what its setup started{there} may still be running.")
}
