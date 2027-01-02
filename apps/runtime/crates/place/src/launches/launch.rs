//! A run, as it is kept in memory while Althar goes on, what a client is shown of it, and its card as its thread keeps it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_agents::processes::StderrTail;
use althar_kit::background::Latch;
use althar_kit::files::FolderMark;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_store::content;
use althar_rt_store::items::Content;
use althar_rules::shell::short_command;
use althar_wire::generated::{Launch as WireLaunch, LaunchEnded};

use super::preview::Preview;
use super::printed::{Printed, ending_line};

/// What a run was asked for of the code host: what there it runs a copy of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefKind {
    Branch,
    PullRequest,
}

/// A branch or a pull request a run was asked for, as its card keeps it to run it again: whatever its branch is by then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ref {
    pub kind: RefKind,
    pub which: String,
}

/// What a run runs a copy of, where that isn't the default branch or a task's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Copied {
    /// As it reads at a glance: `feature/x`, `PR #12 · feature/x`.
    pub label: String,
    /// The commit Althar fetched of it.
    pub commit: String,
    pub again: Ref,
}

/// A run as a client is shown it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownLaunch {
    /// It: the process it is.
    pub id: String,
    /// The task it runs in the worktree of; none for a copy of the default branch, or of a branch or pull request.
    pub task_id: Option<String>,
    /// The branch or pull request it runs a copy of, as it reads at a glance; none for the default branch or a task's.
    pub branch: Option<String>,
    /// Which of the project's runnables it runs.
    pub runnable_id: String,
    /// Where it runs, in words: the task's title, or the branch.
    pub at: String,
    /// What it runs.
    pub command: String,
    /// What it is at a glance: the runnable's name, or the command as it reads at a glance.
    pub label: String,
    /// Where it answers, once it says.
    pub url: Option<String>,
    pub started_at: String,
    /// When it ended by itself, and its exit code where it had one.
    pub ended: Option<(String, Option<i64>)>,
    pub worker_id: Option<String>,
    /// Where it answers as it reads, where what a window opens is its preview: the worker, and the port there.
    pub reads: Option<String>,
}

/// A run that goes on, as the process it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningLaunch {
    pub pid: u32,
    pub project_id: String,
    /// The task whose folder it runs in; none for a copy of the default branch, or of a branch or pull request.
    pub task_id: Option<String>,
}

/// A run.
pub(super) struct Launch {
    pub id: String,
    /// The process it is, which leads its group; none for one on a worker.
    pub pid: Option<u32>,
    /// The worker it runs on, in its task's folder there.
    pub worker_id: Option<String>,
    pub project_id: String,
    pub task_id: Option<String>,
    pub runnable_id: String,
    pub name: Option<String>,
    /// Where it runs, in words.
    pub at: String,
    pub copied: Option<Copied>,
    pub binding_id: String,
    pub command: String,
    /// The folder it runs in.
    pub folder: PathBuf,
    /// Which folder that was as it started, even if another is later put at the same path.
    pub mark: FolderMark,
    pub started_at: String,
    pub stderr: StderrTail,
    /// How what it serves is read, where it runs on a worker.
    pub preview: Option<Preview>,
    /// The end of what it printed, both streams.
    pub printed: Arc<Mutex<Printed>>,
    pub now: Mutex<Now>,
    /// Open once it is asked to stop.
    pub stop: Latch,
    /// Open once its card is posted, or it won't be: until then its end isn't said.
    pub posted: Latch,
    /// Open once nothing of its process group runs, and the copy it ran in, where that was its own, is gone.
    pub closed: Latch,
}

/// What of a run changes while it goes.
#[derive(Clone, Debug, Default)]
pub(super) struct Now {
    /// Its card, in the thread it was asked for in.
    pub card: Option<String>,
    pub url: Option<String>,
    /// Where it answers as it reads, on a worker: the worker as the person named it, and the port there.
    pub reads: Option<String>,
    pub ended: Option<Ended>,
    /// It was stopped, not ended by itself.
    pub stopped: bool,
}

/// How a run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ended {
    pub at: String,
    pub code: Option<i64>,
    /// The signal that killed it, where one did.
    pub signal: Option<String>,
}

/// A lock, whatever became of whoever held it last: nothing here is left half changed under one.
pub(super) fn locked<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Launch {
    pub fn now(&self) -> MutexGuard<'_, Now> {
        locked(&self.now)
    }

    /// It ended so: one on a worker answers nowhere from then.
    pub fn ends(&self, ended: Ended) {
        let mut now = self.now();
        now.ended = Some(ended);
        if self.worker_id.is_some() {
            now.url = None;
        }
    }

    /// Whether it goes on still.
    pub fn is_going(&self) -> bool {
        self.now().ended.is_none()
    }

    /// Whether it was stopped and nothing of it runs any more, though the list may have it a moment longer.
    pub fn is_over_as_stopped(&self) -> bool {
        self.now().stopped && self.closed.is_open()
    }

    /// The end of what it printed.
    pub fn printed(&self) -> String {
        locked(&self.printed).text()
    }

    /// What it is at a glance.
    fn label(&self) -> String {
        (self.name.clone()).unwrap_or_else(|| short_command(&self.command))
    }

    /// What a client is shown of it.
    pub fn shown(&self) -> ShownLaunch {
        let now = self.now().clone();
        ShownLaunch {
            id: self.id.clone(),
            task_id: self.task_id.clone(),
            branch: self.copied.as_ref().map(|copied| copied.label.clone()),
            runnable_id: self.runnable_id.clone(),
            at: self.at.clone(),
            command: self.command.clone(),
            label: self.label(),
            url: now.url,
            started_at: self.started_at.clone(),
            ended: now.ended.map(|ended| (ended.at, ended.code)),
            worker_id: self.worker_id.clone(),
            reads: now.reads,
        }
    }

    /// Its card as its thread keeps it: what it runs, where it answers, and how it ended, with its last line.
    pub fn card(&self) -> Content {
        let now = self.now().clone();
        let ended = now.ended.map(|ended| {
            let last = (!now.stopped)
                .then(|| ending_line(&self.printed(), ended.code, &self.stderr.text()))
                .flatten();
            ended_card(ended.at, ended.code, now.stopped, last)
        });
        let again = self.copied.as_ref().map(|copied| {
            let kind = match copied.again.kind {
                RefKind::Branch => "branch",
                RefKind::PullRequest => "pull_request",
            };
            fields! { "kind" => kind, "which" => copied.again.which.as_str() }
        });
        content!(Run;
            "launchId" => self.id.as_str(),
            "taskId" => self.task_id.as_deref(),
            "branch" => self.copied.as_ref().map(|copied| copied.label.as_str()),
            "ref" => again,
            "runnableId" => self.runnable_id.as_str(),
            "name" => self.label(),
            "where" => self.at.as_str(),
            "command" => self.command.as_str(),
            "url" => now.url,
            "shown" if now.reads,
            "startedAt" => self.started_at.as_str(),
            "ended" => ended,
        )
    }
}

/// How a run ended, as its card keeps it.
pub(super) fn ended_card(
    at: String,
    code: Option<i64>,
    stopped: bool,
    last: Option<String>,
) -> Json {
    fields! { "at" => at, "code" => code, "stopped" => stopped, "last" => last }
}

/// A run as the wire has it.
pub fn wire_of(launch: &ShownLaunch) -> WireLaunch {
    let mut wire = WireLaunch {
        branch: launch.branch.clone(),
        command: launch.command.clone(),
        ended: launch.ended.as_ref().map(|(at, code)| LaunchEnded {
            at: at.clone(),
            code: code.map(|code| (code as f64).into()),
            extra: Default::default(),
        }),
        id: launch.id.clone(),
        label: Some(launch.label.clone()),
        name: None,
        runnable_id: Some(launch.runnable_id.clone()),
        shown: launch.reads.clone(),
        started_at: launch.started_at.clone(),
        task_id: launch.task_id.clone(),
        url: launch.url.clone(),
        r#where: launch.at.clone(),
        worker_id: launch.worker_id.clone(),
        extra: Default::default(),
    };
    if wire.branch.is_none() {
        // Said as null, as the TypeScript says it, where the contract lets it be left out.
        let none = serde_json::Value::Null;
        wire.extra.insert("branch".to_owned(), none);
    }
    wire
}
