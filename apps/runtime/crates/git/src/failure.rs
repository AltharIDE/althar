//! A git command that failed, as it is kept (`GitFailed` in packages/runtime/src/kit/errors/errors.ts): what it ran,
//! where, what git said and how it ended.

use std::fmt;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_kit::errors::{ErrorCode, GitSystem};

use crate::said;

/// A git command that failed. In words, what git said in a line with no secret in it (`said::git_summary`), so whatever
/// prints an error, as a log does, says it.
#[derive(Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", said::git_summary(.0, None))]
pub struct GitFailed(Box<GitFailure>);

/// What is known of a git command that failed.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct GitFailure {
    /// Its arguments, without what Althar puts before them.
    pub args: Vec<String>,
    /// The folder it ran in.
    pub cwd: PathBuf,
    /// What it wrote to stderr, trimmed.
    pub stderr: String,
    /// Why it couldn't start, or the output limit Althar itself stopped it at: never something git wrote.
    pub reason: Option<String>,
    /// Its exit code; 128 where a signal ended it.
    pub code: Option<i64>,
    /// The signal that ended it.
    pub signal: Option<String>,
    /// How long it had, where its time ran out.
    pub timed_out: Option<Duration>,
    /// This computer has no git to run, and the system it runs.
    pub missing: Option<System>,
    /// The folder it was to run in isn't there.
    pub gone: bool,
}

/// The system a computer runs, as how to get git goes by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    /// macOS.
    Macos,
    /// Windows.
    Windows,
    /// Linux, and any other.
    Linux,
}

impl System {
    /// The one this computer runs.
    pub fn here() -> Self {
        if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    /// Its word, as the error keeps it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }
}

impl GitFailed {
    /// A failure Althar tells itself: of what git said or didn't, in its own words.
    pub(crate) fn telling(args: &[&str], cwd: &Path, stderr: impl Into<String>) -> Self {
        Self::from(GitFailure {
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            cwd: cwd.to_owned(),
            stderr: stderr.into(),
            ..GitFailure::default()
        })
    }

    /// The code a client is told it by (packages/runtime/src/kit/errors/errorCodes.ts).
    pub fn error_code(&self) -> ErrorCode {
        match self.missing {
            None => ErrorCode::GitFailed,
            Some(system) => ErrorCode::GitMissing {
                on: match system {
                    System::Macos => GitSystem::Macos,
                    System::Windows => GitSystem::Windows,
                    System::Linux => GitSystem::Linux,
                },
            },
        }
    }
}

impl From<GitFailure> for GitFailed {
    fn from(failure: GitFailure) -> Self {
        Self(Box::new(failure))
    }
}

impl Deref for GitFailed {
    type Target = GitFailure;

    fn deref(&self) -> &GitFailure {
        &self.0
    }
}

/// Its fields with no secret in them, for what prints an error whole: a header git echoed, a token in a URL.
impl fmt::Debug for GitFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitFailure")
            .field("args", &said::redacted(&self.args.join(" ")))
            .field("cwd", &said::redacted(&self.cwd.to_string_lossy()))
            .field("stderr", &said::redacted(&self.stderr))
            .field("reason", &self.reason.as_deref().map(said::redacted))
            .field("code", &self.code)
            .field("signal", &self.signal)
            .field("timed_out", &self.timed_out)
            .field("missing", &self.missing)
            .field("gone", &self.gone)
            .finish()
    }
}

impl fmt::Debug for GitFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

/// How a command that didn't work ended, as `no_git` reads it.
#[derive(Clone, Copy, Debug)]
pub struct Ending<'a> {
    /// The system's code where it couldn't start: `ENOENT` for a command not found.
    pub start_code: Option<&'a str>,
    /// What it said.
    pub stderr: &'a str,
}

/// The system this computer runs, where a command failed as there is no git on it: none was found to start, though the
/// folder it was to start in is there (for one that's gone the system says the same), or a Mac's stands for tools it
/// lacks.
pub fn no_git(ending: Ending<'_>, folder_there: bool, system: System) -> Option<System> {
    let missing = if ending.start_code == Some("ENOENT") {
        folder_there
    } else {
        // What a Mac's own `git` says where the Command Line Tools it stands for aren't installed.
        system == System::Macos
            && (ending.stderr.contains("xcode-select: ")
                || ending.stderr.contains("invalid active developer path"))
    };
    missing.then_some(system)
}
