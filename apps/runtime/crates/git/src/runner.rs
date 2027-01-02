//! The git commands the runtime runs itself, outside any agent (packages/runtime/src/kit/git/git.ts). They never prompt:
//! a command that would ask for a password fails instead. They run with the repository's hooks off (docs/architecture/
//! 07): adding a worktree would otherwise run its `post-checkout` hook, code from the repository, on the person's
//! machine. In a copy made to read someone else's code (`Git::add_read_copy`), they run without the person's config or
//! the system's.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{AfterOpen, after_open, startup};
use althar_kit::clock::SharedClock;
use althar_kit::machine::spawner::{Command, Ended, Spawner, reaches_remote};

use crate::environment::{Environment, Variables};
use crate::failure::{Ending, GitFailed, GitFailure, System, no_git};
use crate::forks::Forks;
use crate::js;
use crate::kept::Kept;
use crate::mending::Menders;
use crate::paths;
use crate::ssh_hosts::SshHosts;
use crate::stands_on::Noting;
use crate::worktree_links::link_broke;

/// Where a picked folder is inside a Flatpak: the document portal's FUSE mount, where a cwd makes getcwd fail.
const PORTAL: &str = "/run/flatpak/doc";

/// As much output as Althar reads from one git command, both outputs together.
pub(crate) const MAX_OUTPUT: usize = 16 * 1024 * 1024;

/// How long a git command that stays on this computer has.
pub(crate) const MINUTE: Duration = Duration::from_secs(60);

/// How a git command runs in a folder: its arguments, and where its process starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunsAs {
    /// What git is given.
    pub args: Vec<OsString>,
    /// The folder its process starts in.
    pub cwd: PathBuf,
}

/// How a git command runs in `cwd`: for the portal's FUSE mount, its git directory and work tree are named, and the
/// child starts in the app `home`, never inheriting a possibly stale portal cwd; everywhere else it starts in the folder
/// itself.
///
/// A picked folder's path is the document portal's mount inside a Flatpak, where git's own getcwd fails: `git -C
/// <portal> status` answers "unable to get current working directory".
pub fn git_in<S: AsRef<OsStr>>(cwd: &Path, args: &[S], home: &Path) -> RunsAs {
    let args = args.iter().map(|arg| arg.as_ref().to_owned());
    let named = cwd.to_string_lossy();
    let in_portal = named
        .strip_prefix(PORTAL)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    if !in_portal {
        return RunsAs {
            args: args.collect(),
            cwd: cwd.to_owned(),
        };
    }
    let mut all: Vec<OsString> = vec![
        "--git-dir".into(),
        paths::posix_join(&named, ".git").into(),
        "--work-tree".into(),
        cwd.into(),
    ];
    all.extend(args);
    RunsAs {
        args: all,
        cwd: home.to_owned(),
    }
}

/// What git is made of: where its commands start, the runtime's clock, what it waits for before it reaches a remote, and
/// the environment its commands start from.
pub struct Parts {
    /// Where its commands start: the runtime's lanes.
    pub spawner: Arc<dyn Spawner>,
    /// The runtime's clock, which its deadlines go by.
    pub clock: SharedClock,
    /// What a fetch waits for: the first screen shown, on the desktop.
    pub opened: AfterOpen,
    /// The environment its commands start from.
    pub environment: Environment,
}

/// Althar's own git, as one runtime has it. A copy shares all it keeps; `foreground`, `looking`, `noting` and `untouched`
/// give one whose commands run another way.
#[derive(Clone)]
pub struct Git {
    pub(crate) shared: Arc<Shared>,
    /// What every command runs with besides, as `untouched` sets it for a folder someone else works in.
    aside: Arc<Variables>,
    /// The person waits on its commands: they never wait behind the background's.
    first: bool,
    noting: Noting,
}

/// What every copy of a runtime's git shares.
pub(crate) struct Shared {
    pub(crate) spawner: Arc<dyn Spawner>,
    /// The runtime's own clock, which tells no answer it was read.
    clock: SharedClock,
    opened: AfterOpen,
    pub(crate) environment: Environment,
    pub(crate) menders: Menders,
    pub(crate) kept: Kept,
    pub(crate) forks: Forks,
    pub(crate) ssh_hosts: SshHosts,
}

/// A git command's exit code and output, for a command whose failure says something, such as `merge-tree`'s conflicts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Its exit code; 128 where it couldn't start, was stopped, or its time ran out.
    pub code: i64,
    /// What it wrote, trimmed.
    pub stdout: String,
}

impl Outcome {
    /// Whether git did what it was asked.
    pub fn is_ok(&self) -> bool {
        self.code == 0
    }
}

/// How often git is asked again where it met a worktree being made, and how long after.
const AGAIN: usize = 10;
const BEING_MADE: Duration = Duration::from_millis(20);

/// Whether git ended as it read the record of a worktree another git had begun and not written: `fatal: failed to read
/// .git/worktrees/one/commondir: Success`.
fn is_being_made(stderr: &str) -> bool {
    stderr.contains("failed to read ") && stderr.contains("/commondir: ")
}

/// One run of git: what it is given, and how what it says is kept.
#[derive(Clone)]
pub(crate) struct Run {
    pub(crate) args: Vec<OsString>,
    /// Over Althar's own environment.
    pub(crate) env: Variables,
    /// What it reads; its input is closed at once where there is none.
    pub(crate) input: Option<Vec<u8>>,
    pub(crate) timeout: Duration,
    /// Its output's space at either end left out.
    pub(crate) trim: bool,
    /// Its output is bytes, given back as base64.
    pub(crate) base64: bool,
    pub(crate) max: usize,
}

impl Run {
    /// It again, after git ended with the new branch it was to have made and no worktree on it: the branch is taken as it
    /// is (`-B`). One that stood before is refused the first time, in other words.
    fn with_its_branch_made(&self) -> Self {
        let mut again = self.clone();
        for arg in again.args.iter_mut().filter(|arg| *arg == "-b") {
            *arg = "-B".into();
        }
        again
    }

    pub(crate) fn new<S: AsRef<OsStr>>(args: impl IntoIterator<Item = S>) -> Self {
        Self {
            args: args
                .into_iter()
                .map(|arg| arg.as_ref().to_owned())
                .collect(),
            env: Variables::new(),
            input: None,
            timeout: MINUTE,
            trim: true,
            base64: false,
            max: MAX_OUTPUT,
        }
    }

    pub(crate) fn within(self, timeout: Duration) -> Self {
        Self { timeout, ..self }
    }

    pub(crate) fn with(self, env: Variables) -> Self {
        Self { env, ..self }
    }

    pub(crate) fn exactly(self) -> Self {
        Self {
            trim: false,
            ..self
        }
    }

    pub(crate) fn reading(self, input: impl Into<Vec<u8>>) -> Self {
        Self {
            input: Some(input.into()),
            ..self
        }
    }

    /// Its first argument, as the TypeScript names a command by.
    fn name(&self) -> &OsStr {
        self.args
            .first()
            .map_or(OsStr::new(""), OsString::as_os_str)
    }
}

/// How a git process ended.
pub(crate) struct Answer {
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    /// Why it didn't work; none where it did.
    pub(crate) failure: Option<Why>,
}

/// Why a git process didn't work.
#[derive(Default)]
pub(crate) struct Why {
    reason: Option<String>,
    pub(crate) code: Option<i64>,
    start_code: Option<String>,
    signal: Option<String>,
    timed_out: Option<Duration>,
}

impl Answer {
    /// Its exit code, 128 where it has none.
    pub(crate) fn code(&self) -> i64 {
        self.failure
            .as_ref()
            .map_or(0, |why| why.code.unwrap_or(128))
    }

    fn of(ended: Ended) -> Self {
        let over = ended
            .over
            .then(|| "git said more than Althar reads.".to_owned());
        let failure = match ended.error {
            // It couldn't start, as for a git that isn't there: what the system said, with its code.
            Some(error) => Some(Why {
                reason: over.or(Some(error.message)),
                start_code: error.code,
                ..Why::default()
            }),
            None if ended.code == Some(0) && over.is_none() => None,
            None => Some(Why {
                reason: over,
                code: Some(ended.code.unwrap_or(128)),
                signal: ended.signal,
                ..Why::default()
            }),
        };
        Self {
            stdout: ended.stdout,
            stderr: ended.stderr,
            failure,
        }
    }
}

impl Git {
    /// Althar's own git, of these parts.
    pub fn new(parts: Parts) -> Self {
        Self {
            shared: Arc::new(Shared {
                spawner: parts.spawner,
                clock: parts.clock.clone(),
                opened: parts.opened,
                environment: parts.environment,
                menders: Menders::default(),
                kept: Kept::default(),
                forks: Forks::default(),
                ssh_hosts: SshHosts::default(),
            }),
            aside: Arc::default(),
            first: false,
            noting: Noting::nowhere(parts.clock),
        }
    }

    /// The same git, its commands the person's: a window's call, which never waits behind the background's.
    pub fn foreground(&self) -> Self {
        Self {
            first: true,
            ..self.clone()
        }
    }

    /// The same git, what it reads noted in the answer being worked out.
    pub fn noting(&self, noting: Noting) -> Self {
        Self {
            noting,
            ..self.clone()
        }
    }

    /// Where what it reads is noted.
    pub fn notes(&self) -> &Noting {
        &self.noting
    }

    /// The same git with git's optional locks off, for commands that only look: `git status` then neither takes the
    /// index's lock nor writes a refreshed index back, so a folder another tool has open reads as it is, with no copy of
    /// its index to make, as reading many does.
    pub fn looking(&self) -> Self {
        self.beside(BTreeMap::from([(
            "GIT_OPTIONAL_LOCKS".to_owned(),
            "0".to_owned(),
        )]))
    }

    /// The same git, with these variables for every command in place of any it had so.
    pub(crate) fn beside(&self, aside: Variables) -> Self {
        Self {
            aside: Arc::new(aside),
            ..self.clone()
        }
    }

    /// The environment its commands start from.
    pub fn environment(&self) -> &Environment {
        &self.shared.environment
    }

    /// A git command's output, trimmed.
    pub async fn git<S: AsRef<OsStr>>(
        &self,
        cwd: &Path,
        args: impl IntoIterator<Item = S>,
    ) -> Result<String, GitFailed> {
        self.run(cwd, Run::new(args)).await
    }

    /// A git command that gives up after `timeout`, for those that reach the network.
    pub async fn git_within<S: AsRef<OsStr>>(
        &self,
        timeout: Duration,
        cwd: &Path,
        args: impl IntoIterator<Item = S>,
    ) -> Result<String, GitFailed> {
        self.run(cwd, Run::new(args).within(timeout)).await
    }

    /// A git command's exit code and output, for a command whose failure says something, such as `merge-tree`'s
    /// conflicts.
    pub async fn outcome<S: AsRef<OsStr>>(
        &self,
        cwd: &Path,
        args: impl IntoIterator<Item = S>,
    ) -> Outcome {
        self.outcome_with(Variables::new(), cwd, args).await
    }

    /// A git command run with `env` over Althar's own: a commit written as someone (`Git::committer_identity`).
    pub async fn git_with<S: AsRef<OsStr>>(
        &self,
        env: Variables,
        cwd: &Path,
        args: impl IntoIterator<Item = S>,
    ) -> Result<String, GitFailed> {
        self.run(cwd, Run::new(args).with(env)).await
    }

    /// As `outcome`, with `env` over Althar's own.
    pub async fn outcome_with<S: AsRef<OsStr>>(
        &self,
        env: Variables,
        cwd: &Path,
        args: impl IntoIterator<Item = S>,
    ) -> Outcome {
        let answer = self.run_process(cwd, &Run::new(args).with(env)).await;
        Outcome {
            code: answer.code(),
            stdout: js::trim(&answer.stdout).to_owned(),
        }
    }

    /// A git command's output exactly as it wrote it, for output whose spaces and last line matter, such as a diff.
    pub async fn exactly<S: AsRef<OsStr>>(
        &self,
        cwd: &Path,
        args: impl IntoIterator<Item = S>,
    ) -> Result<String, GitFailed> {
        self.run(cwd, Run::new(args).exactly()).await
    }

    /// A git command with text on stdin, for lists too large to pass in its arguments: its output exactly.
    pub async fn with_input<S: AsRef<OsStr>>(
        &self,
        cwd: &Path,
        input: impl Into<Vec<u8>>,
        args: impl IntoIterator<Item = S>,
    ) -> Result<String, GitFailed> {
        self.run(cwd, Run::new(args).exactly().reading(input)).await
    }

    /// Runs git, and once more where a worktree it couldn't open for its link to its repository was repaired, where
    /// Althar knows it.
    pub(crate) async fn run(&self, cwd: &Path, run: Run) -> Result<String, GitFailed> {
        // When it began is read aside: it says nothing of git's answer, and a card standing on that answer is kept as
        // before.
        let since = self.noting.time_aside();
        match self.run_past_one_being_made(cwd, &run).await {
            Err(failed) if link_broke(&failed.stderr) => {
                if self.shared.menders.mend(cwd, since).await {
                    self.run_past_one_being_made(cwd, &run).await
                } else {
                    Err(failed)
                }
            }
            answered => answered,
        }
    }

    /// Runs git, and its `worktree` again where it met the record of another worktree that a git beside it was still
    /// writing, as where several tasks are made at once: git ends there, before it has made a worktree of its own.
    async fn run_past_one_being_made(&self, cwd: &Path, run: &Run) -> Result<String, GitFailed> {
        let mut answered = self.run_once(cwd, run).await;
        let mut again = None;
        for _ in 0..AGAIN {
            match &answered {
                Err(failed) if run.name() == "worktree" && is_being_made(&failed.stderr) => {}
                _ => break,
            }
            self.shared.clock.sleep(BEING_MADE).await;
            let run = again.get_or_insert_with(|| run.with_its_branch_made());
            answered = self.run_once(cwd, run).await;
        }
        answered
    }

    async fn run_once(&self, cwd: &Path, run: &Run) -> Result<String, GitFailed> {
        let running = async {
            let answer = self.run_process(cwd, run).await;
            if answer.failure.is_some() {
                return Err(self.failed_with(&run.args, cwd, answer));
            }
            Ok(if run.trim {
                js::trim(&answer.stdout).to_owned()
            } else {
                answer.stdout
            })
        };
        if run.name() == "fetch" || run.name() == "ls-remote" {
            // What reaches a remote waits for the first screen, and is a stage of the launch.
            let clock = self.noting.clock();
            return after_open(
                &self.shared.opened,
                startup(clock, "repository-fetch", running),
            )
            .await;
        }
        running.await
    }

    /// A git command's failure: what it said, and how it ended.
    pub(crate) fn failed_with(&self, args: &[OsString], cwd: &Path, answer: Answer) -> GitFailed {
        let there = git_in(cwd, args, &self.shared.environment.home())
            .cwd
            .exists();
        let why = answer.failure.unwrap_or_default();
        let missing = no_git(
            Ending {
                start_code: why.start_code.as_deref(),
                stderr: &answer.stderr,
            },
            there,
            System::here(),
        );
        GitFailed::from(GitFailure {
            args: args
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect(),
            cwd: cwd.to_owned(),
            stderr: js::trim(&answer.stderr).to_owned(),
            reason: why.reason,
            code: why.code,
            signal: why.signal,
            timed_out: why.timed_out,
            missing,
            gone: !there,
        })
    }

    /// Runs git in `cwd` with nothing to ask on: in a session of its own, so no terminal is its (ssh asks for a host key
    /// on the terminal, not on stdin), and its stdin is what it is given or closed. Past its time the whole session's
    /// group is stopped, ssh with git, and what it was asked is answered then, not once its output closes: a root that
    /// exited can leave descendants holding it. Whoever waits on it leaving stops it too.
    pub(crate) async fn run_process(&self, cwd: &Path, run: &Run) -> Answer {
        // What git says when asked straight out can't be looked at again without asking it again: an answer that waits
        // on it isn't kept.
        self.noting
            .unsure(&format!("git {}", run.name().to_string_lossy()));
        let mut over = (*self.aside).clone();
        over.extend(run.env.clone());
        let environment = &self.shared.environment;
        let mut args: Vec<OsString> = vec!["-c".into(), "core.hooksPath=/dev/null".into()];
        args.extend(run.args.iter().cloned());
        let at = git_in(cwd, &args, &environment.home());
        let env = environment.of_git_in(cwd, &over);
        let started = self.shared.spawner.start(Command {
            command: "git".into(),
            args: at.args,
            cwd: Some(at.cwd),
            env: env
                .into_iter()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
            // Windows has no sessions to leave.
            detached: !cfg!(windows),
            input: run.input.clone(),
            max: run.max,
            first: self.first,
            // A fetch or a push waits on the network, in a lane of its own: never what a read of the repository waits
            // behind.
            network: reaches_remote(&run.args),
            base64: run.base64,
        });
        let time_up = self.shared.clock.sleep(run.timeout);
        tokio::select! {
            biased;
            ended = started.ended() => Answer::of(ended),
            () = time_up => Answer {
                stdout: String::new(),
                stderr: String::new(),
                failure: Some(Why {
                    timed_out: Some(run.timeout),
                    ..Why::default()
                }),
            },
        }
    }
}
