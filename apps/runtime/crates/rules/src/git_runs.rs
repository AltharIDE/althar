//! The git commands of a line the person allowed: what their yes lets past git's guard, and no other (`push_guard`).

use serde::Serialize;

use crate::context::RuleContext;
use crate::git::{PUSH_OPTIONS_WITH_VALUE, git_call};
use crate::js::{self, pattern::patterns};
use crate::kinds::Line;
use crate::places::walk_folders;
use crate::shell::{ASSIGNMENT, Words, name_of, parse};
use crate::system::{Asked, Machine};

patterns! {
    REDIRECT = new(r"^(\d*|&)[<>]");
}

/// A git command of a line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GitRun {
    /// Git's own words, as `ps` shows them: its program by name, its words unquoted, one space between.
    pub words: String,
    /// The folder it runs in, after the line's `cd`s and its `-C`; none where Althar can't tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// What it pushes to, for a push.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push: Option<Push>,
}

/// Where a push goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Push {
    /// The remote it names (`origin`, a URL), or none where it names none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
}

/// The remote a push names: `--repo`'s, or its first word that isn't an option.
fn push_remote_of(args: &[String]) -> Option<String> {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if let Some(remote) = arg.strip_prefix("--repo=") {
            return Some(remote.to_owned());
        }
        if arg == "--repo" {
            return args.next().cloned();
        }
        if PUSH_OPTIONS_WITH_VALUE.contains(&arg.as_str()) {
            args.next();
        } else if !arg.starts_with('-') {
            return Some(arg.clone());
        }
    }
    None
}

/// The git commands of a line, from where the agent's shell is, or the task's worktree where that isn't known; none of one
/// that would take too much to read, so nothing of it gets a pass.
pub fn git_runs_of(command: &str, context: &RuleContext, machine: &Machine) -> Vec<GitRun> {
    let asked = Asked::of(machine);
    let effort = &asked.effort;
    let line = Line::of(context, &asked);
    let (start, known) = line.shell();
    let mut runs = Vec::new();
    let read = parse(command, effort);
    walk_folders(
        &read,
        Some(&start),
        known,
        &line,
        effort,
        |written, folders| {
            let set = written
                .iter()
                .take_while(|word| ASSIGNMENT.test(word))
                .count();
            let words = js::rest(written, set);
            if name_of(js::word(words, 0)) != "git" {
                return;
            }
            // Its redirects, which the parse puts last, are the shell's, not git's.
            let own: Words = std::iter::once("git".to_owned())
                .chain(
                    js::rest(words, 1)
                        .iter()
                        .take_while(|word| !REDIRECT.test(word))
                        .cloned(),
                )
                .collect();
            let folder = match folders {
                [only] if !only.blind => only.at.as_deref(),
                _ => None,
            };
            let call =
                folder.and_then(|folder| git_call(&own, folder, &line.places().system.paths));
            runs.push(GitRun {
                words: js::trim(&js::single_spaced(&own.join(" "))).to_owned(),
                push: call
                    .as_ref()
                    .filter(|call| call.subcommand == "push")
                    .map(|call| Push {
                        remote: push_remote_of(&call.args),
                    }),
                folder: call
                    .filter(|call| call.elsewhere.is_empty())
                    .map(|call| call.cwd),
            });
        },
    );
    if effort.is_over() {
        return Vec::new();
    }
    runs
}
