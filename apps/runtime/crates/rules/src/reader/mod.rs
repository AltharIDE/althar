//! What a role that only reads may do: the lead of a review, or the coordinator in its own copies (ADR-058).
//!
//! Nothing here asks a person: a reader's request is allowed or refused.

mod flags;
mod git;
mod held;
mod line;
mod names;
mod programs;
mod substitutions;
mod variables;

use serde::{Deserialize, Serialize};

use crate::context::TOO_MUCH;
use crate::places::secret_reason;
use crate::request::{PermissionRequest, ToolKind};
use crate::shell::reads_web;
use crate::system::{Asked, Machine};

/// What a reader's request is answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "verdict", rename_all = "lowercase")]
pub enum ReaderVerdict {
    /// Allowed.
    Allow,
    /// Refused.
    Deny {
        /// Why.
        reason: String,
    },
}

impl ReaderVerdict {
    fn of(reason: Option<impl Into<String>>) -> Self {
        reason.map_or(Self::Allow, |reason| Self::Deny {
            reason: reason.into(),
        })
    }
}

/// How far a reader's commands are trusted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trust {
    /// Not: it may read a repository from outside the project, as the lead of a review does.
    #[default]
    None,
    /// The coordinator, in its own copies of the project's repositories: it may also run `$(…)` and backticks whose
    /// commands only look, a few programs that say how the computer stands (`uptime`), and list tags with patterns.
    Trusted,
    /// The same, in a sandbox held to its folder: what a command writes stays in its copies, so it may `git fetch` there
    /// wherever the command asks, as in a loop.
    Contained,
}

/// Why an offline reader's fetch is refused: what it reviews came from outside the project.
pub const OFFLINE: &str = "This review has no network: the pull request is from outside the project, and its words could send you to a page of their choosing. Read the pull request with read_pull_request, and its code in your copy.";

/// Where a trusted reader's own tools may read (ADR-058): none of `denied` but what `allowed` gives back, real paths, as
/// its sandbox holds its commands. Its agent's tools for reading and searching aren't in the sandbox, so the rules hold them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Reads {
    /// What it is given back.
    pub allowed: Vec<String>,
    /// What it may not read.
    pub denied: Vec<String>,
}

/// How a reader is held: see [`decide_reader`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ReaderOptions {
    /// Whether read-only web commands may go through.
    #[serde(default)]
    pub web: bool,
    /// Whether it reaches nothing on the network, as the lead of a review of a pull request from outside the project.
    #[serde(default)]
    pub offline: bool,
    /// The folder the agent works in, which the paths it names are read from.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Whether it is trusted.
    #[serde(default)]
    pub trusted: bool,
    /// Whether a trusted one's agent runs its commands in a sandbox held to its folder.
    #[serde(default)]
    pub contained: bool,
    /// Where a trusted one's own tools may read.
    #[serde(default)]
    pub reads: Option<Reads>,
}

impl ReaderOptions {
    fn trust(&self) -> Trust {
        match (self.trusted, self.contained) {
            (false, _) => Trust::None,
            (true, false) => Trust::Trusted,
            (true, true) => Trust::Contained,
        }
    }
}

/// Whether a title is the name of one of Althar's own tools.
pub(crate) fn is_althar_tool(title: &str) -> bool {
    ["mcp__althar__", "mcp.althar.", "althar_"]
        .iter()
        .any(|start| title.starts_with(start))
}

/// Why a command's words would change something or run another program, or nothing when they only look.
pub fn reader_words_reason(words: &[String], trust: Trust) -> Option<String> {
    programs::words_reason(words, trust)
}

/// Decides a request from a role that only reads.
pub fn decide_reader(
    request: &PermissionRequest,
    options: &ReaderOptions,
    machine: &Machine,
) -> ReaderVerdict {
    let asked = Asked::of(machine);
    let verdict = decided(request, options, &asked);
    if asked.effort.is_over() {
        return ReaderVerdict::of(Some(TOO_MUCH));
    }
    verdict
}

fn decided(
    request: &PermissionRequest,
    options: &ReaderOptions,
    asked: &Asked<'_>,
) -> ReaderVerdict {
    // Althar's own tools answer for themselves: by the name the agent gives the tool, as Claude Code's bridge does only in a
    // call's `_meta` (its title reads `althar: report_review`), or by a title that is that name, as Codex's is.
    if request.althar.is_some() || is_althar_tool(&request.title) {
        return ReaderVerdict::Allow;
    }
    match request.kind {
        ToolKind::Read | ToolKind::Search => {
            // A reader may read anything but where the person keeps keys and sign-ins; a trusted one, no `.env` outside its folder either.
            let system = asked.machine.system(None, None);
            let secret = secret_reason(request, options.cwd.as_deref(), &system, asked);
            ReaderVerdict::of(
                secret.or_else(|| held::read_reason(request, options, &system, asked)),
            )
        }
        ToolKind::Think => ReaderVerdict::Allow,
        ToolKind::Fetch => ReaderVerdict::of(options.offline.then_some(OFFLINE)),
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move => {
            ReaderVerdict::of(Some("This role only reads: a change is a task."))
        }
        ToolKind::Execute | ToolKind::SwitchMode | ToolKind::Other => {
            let command = request
                .given_command()
                .or_else(|| (request.kind == ToolKind::Execute).then(|| request.title.clone()))
                .filter(|command| !command.is_empty());
            let Some(command) = command else {
                return ReaderVerdict::of(Some(
                    "Althar can't tell what this does, and this role only reads.",
                ));
            };
            if options.web && !options.offline && reads_web(&command) {
                return ReaderVerdict::Allow;
            }
            ReaderVerdict::of(line::line_reason(&command, options, asked))
        }
    }
}
