//! What a session's thread is: a task's lead's, the coordinator's or a reviewer's, and where its agent works
//! (packages/runtime/src/sessions/state.ts). Every path is text as it is said to an agent.

use althar_agents::paths::{dirname, join};
use althar_agents::system::System;
use althar_rt_place::reviewing::{Reviewed, Trust};
use althar_wire::generated::ToolRole;

/// Where an agent keeps its canvases' files, in its folder.
pub const CANVASES_FOLDER: &str = ".althar/canvases";

/// One of a task's repositories, in its worktree here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskRepository {
    pub name: String,
    /// What it is to the project, as the person set it.
    pub role: String,
    pub worktree: String,
    /// Its branch; for a plain task's that has none yet, the one it gets once its lead changes the repository.
    pub branch: String,
    /// Whether it is on its branch; not yet for a plain task's that has none.
    pub branched: bool,
    pub base_ref: String,
    pub base_commit: Option<String>,
    pub default_branch: String,
    /// The branch its work goes into, where it isn't the default (ADR-093): kept current with, and never pushed onto, as
    /// the default is.
    pub toward: Option<String>,
    /// The folder inside it the project is about, such as one package of a monorepo; none for all of it.
    pub within: Option<String>,
    /// It is the repository's own checkout, where the person works, as a Local task's is (ADR-091), not a worktree.
    pub local: bool,
    /// The change it is the worktree of, by its name, where the task has several; none for its first.
    pub change: Option<String>,
}

/// What a project works toward in one of its repositories (ADR-093): none for its default branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toward {
    pub name: String,
    pub toward: Option<String>,
    pub default_branch: String,
}

/// A helper a lead started (ADR-087): a session of its own, in a step thread of the task's, working in the worktree of the
/// change it was handed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Helper {
    pub name: String,
    pub brief: String,
    pub change: Option<String>,
    /// In a copy of its own, not the change's worktree.
    pub copy: bool,
    pub copy_of: Option<String>,
    /// What it changes in its copy is kept as a commit for its lead.
    pub writes: bool,
}

/// What of a task a brief says first: its words, and the person's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub title: String,
    pub description: String,
    /// What the person asked for, in their words, where Althar kept it.
    pub request: Option<String>,
}

/// A task's thread: its lead works in the task's worktrees, one per repository it changes, under the project rules. `cwd`
/// is where the lead starts: its first repository's worktree (or the folder in it the project is about), or, with several,
/// the task's folder that holds them side by side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskThread {
    pub thread_id: String,
    pub project_id: String,
    pub task_id: String,
    pub asked: Asked,
    pub worktree: String,
    pub branch: String,
    pub base_ref: String,
    pub base_commit: Option<String>,
    pub default_branch: String,
    pub repositories: Vec<TaskRepository>,
    pub cwd: String,
    /// Someone else's pull request the task reviews, where it is a review: its lead then reads a read-only copy of it,
    /// under the rules of a role that only reads, and, for one from outside the project, offline. None for a task with work
    /// of its own, which reads any pull request it reviews beside it.
    pub review: Option<Reviewed>,
    /// How far the person trusts that pull request's code ("Run it"): with none said, its lead only reads.
    pub trust: Option<Trust>,
    /// None for the task's lead.
    pub helper: Option<Helper>,
}

/// One of the project's repositories, copied fresh into the coordinator's folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepositoryCopy {
    pub name: String,
    /// Where it reads: the project's folder in it, or its root.
    pub path: String,
    pub root: String,
    pub within: Option<String>,
    /// The branch it shows, as its remote has it.
    pub base: String,
    /// It has a remote: with none, the copy shows this computer's own branches (DEV-324).
    pub hosted: bool,
}

/// The project's coordinator thread (docs/architecture/04): it reads the project's repositories, fresh from their default
/// branch, under the rules of a role that only reads, and changes things only through Althar's tools.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoordinatorThread {
    pub thread_id: String,
    pub project_id: String,
    pub project_name: String,
    pub folder: String,
    pub repositories: Vec<RepositoryCopy>,
}

/// A review after a merge (workflow/reviews/mergeReviews.ts): the pull request that merged, by its link and as its host
/// names it, and what of its findings come back to the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merged {
    pub url: String,
    pub words: String,
    /// Only blocking and major findings come back, not any.
    pub only_major: bool,
}

/// A task's review step (docs/architecture/05): another agent reads the task's worktree under the rules of a role that only
/// reads, and reports what it found through Althar's tool. Its thread spans the review's rounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewThread {
    pub merged: Option<Merged>,
    pub thread_id: String,
    pub project_id: String,
    pub task_id: String,
    pub asked: Asked,
    /// The copy of each repository's worktree it reads, and where it starts, as for the lead.
    pub repositories: Vec<TaskRepository>,
    pub cwd: String,
    /// The lead's own worktrees the copies are of, for a review of a task's step: where a task on a worker has its folder
    /// there, beside which its reviewer runs. None for a review after a merge, which reads on the workspace.
    pub leads: Option<Vec<TaskRepository>>,
}

/// A session's thread, by its role.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadContext {
    Task(Box<TaskThread>),
    Coordinator(CoordinatorThread),
    Reviewer(ReviewThread),
}

/// The folder a task's agent starts from where the project is about all of it: its one repository's worktree, or the one
/// that holds its several.
fn holds(repositories: &[TaskRepository]) -> Option<String> {
    let first = repositories.first()?;
    Some(if repositories.len() == 1 {
        first.worktree.clone()
    } else {
        dirname(System::here(), &first.worktree)
    })
}

/// Where a task's agent writes its canvases' files, as canvas_publish and canvas_look read them: in its one repository's
/// copy, whatever folder in it the project is about; with several, in the folder that holds them, never in one of them. Its
/// own, as its worktrees are: the rules let it write there unasked.
pub fn canvases_folder_of(thread: &TaskThread) -> String {
    let folder = holds(&thread.repositories).unwrap_or_else(|| thread.cwd.clone());
    join(System::here(), &[&folder, CANVASES_FOLDER])
}

/// Where a task's agent works, as its rules read it (`RuleContext`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnPlaces {
    /// Where it starts.
    pub worktree: String,
    /// The folders it writes in as its own, unasked.
    pub worktrees: Vec<String>,
    pub canvases: String,
    /// Those that are the person's own checkouts, as a Local task's are (ADR-091), where what isn't committed is theirs
    /// too.
    pub shared: Vec<String>,
}

/// Where a task's agent works.
pub fn own_places_of(thread: &TaskThread) -> OwnPlaces {
    let of = |every: bool| {
        (thread.repositories.iter())
            .filter(|repository| every || repository.local)
            .map(|repository| repository.worktree.clone())
            .collect()
    };
    OwnPlaces {
        worktree: thread.cwd.clone(),
        worktrees: of(true),
        canvases: canvases_folder_of(thread),
        shared: of(false),
    }
}

/// Where an agent starts among a task's repositories: in the one, or the folder in it the project is about; among several,
/// the folder that holds them.
pub fn start_in(repositories: &[TaskRepository]) -> String {
    match repositories {
        [only] => join(
            System::here(),
            &[&only.worktree, only.within.as_deref().unwrap_or_default()],
        ),
        repositories => holds(repositories).unwrap_or_default(),
    }
}

impl ThreadContext {
    pub fn thread_id(&self) -> &str {
        match self {
            Self::Task(thread) => &thread.thread_id,
            Self::Coordinator(thread) => &thread.thread_id,
            Self::Reviewer(thread) => &thread.thread_id,
        }
    }

    pub fn project_id(&self) -> &str {
        match self {
            Self::Task(thread) => &thread.project_id,
            Self::Coordinator(thread) => &thread.project_id,
            Self::Reviewer(thread) => &thread.project_id,
        }
    }

    /// Its task; none for the coordinator's.
    pub fn task_id(&self) -> Option<&str> {
        match self {
            Self::Task(thread) => Some(&thread.task_id),
            Self::Coordinator(_) => None,
            Self::Reviewer(thread) => Some(&thread.task_id),
        }
    }

    /// Where its agent works.
    pub fn cwd(&self) -> &str {
        match self {
            Self::Task(thread) => &thread.cwd,
            Self::Coordinator(thread) => &thread.folder,
            Self::Reviewer(thread) => &thread.cwd,
        }
    }

    /// Every folder its agent works in: a picture an agent points at is read only from inside them.
    pub fn folders(&self) -> Vec<&str> {
        let repositories = match self {
            Self::Task(thread) => thread.repositories.as_slice(),
            Self::Coordinator(_) => &[],
            Self::Reviewer(thread) => thread.repositories.as_slice(),
        };
        let mut folders = vec![self.cwd()];
        for repository in repositories {
            if !folders.contains(&repository.worktree.as_str()) {
                folders.push(&repository.worktree);
            }
        }
        folders
    }

    /// Whether its agent only reads: the coordinator, a reviewer, and a review's lead. It loads nothing of the repository's
    /// own settings. Selected skills are independent of this role; only offline outside reviews omit them.
    pub fn only_reads(&self) -> bool {
        match self {
            Self::Task(thread) => thread.review.is_some() && thread.trust.is_none(),
            Self::Coordinator(_) | Self::Reviewer(_) => true,
        }
    }

    /// Its Althar tools' role.
    pub fn tool_role(&self) -> ToolRole {
        match self {
            Self::Task(_) => ToolRole::Lead,
            Self::Coordinator(_) => ToolRole::Coordinator,
            Self::Reviewer(_) => ToolRole::Reviewer,
        }
    }

    /// Whether it is told Althar's records again once its context was compacted: the coordinator, and a task's lead with
    /// work of its own; never a reviewer, a review's lead or a helper.
    pub fn is_told_again(&self) -> bool {
        match self {
            Self::Task(thread) => thread.review.is_none() && thread.helper.is_none(),
            Self::Coordinator(_) => true,
            Self::Reviewer(_) => false,
        }
    }
}

/// How a session began, where a turn was its first: started for the work, or handed over to a fresh one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Starting {
    Start,
    Handover,
}

impl Starting {
    /// Its name, as a turn's timings keep it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Handover => "handover",
        }
    }
}

/// Why a session's brief is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    Start,
    /// A refresh after compaction.
    Compaction,
    /// Another agent takes over, from the one named where Althar knows it.
    Takeover {
        from: Option<String>,
    },
    /// A fresh session after loss or a move.
    Handover {
        lost: bool,
    },
}

/// What a new session's first turn starts with, and what it asks for with nothing waiting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Brief {
    pub text: String,
    pub closing: String,
    /// A session opened just to pursue a goal needs ordinary input if the goal was stopped.
    pub only_for_goal: bool,
    /// A chat's with a conversation already: it waits for what is asked next, a message or a goal, and starts nothing on its
    /// own.
    pub waits_for_words: bool,
    /// A chat's with a conversation already: `text` is empty until its first turn is made, which writes it from the thread as
    /// it stands then, since that may be long after it started, and what was said may wait in the queue by then (Try again).
    /// Why it was started, for its words.
    pub carries_on: Option<Why>,
    /// What its session was given, said last in `text`: what its sandbox lets through, and its skills.
    pub given: Vec<String>,
    /// The person started or switched to the agent: its first turn is theirs, and goes on at once (ADR-037).
    pub by_person: bool,
    /// A fresh session taking over from one whose context was full, rather than one started for the work: its first turn's
    /// line says which.
    pub starting: Option<Starting>,
}

impl Brief {
    /// This one, in `text`, with what its session was given after it.
    pub fn written(&self, text: String) -> Self {
        let mut parts = vec![text];
        parts.extend(self.given.iter().cloned());
        Self {
            text: parts.join("\n\n"),
            carries_on: None,
            ..self.clone()
        }
    }
}
