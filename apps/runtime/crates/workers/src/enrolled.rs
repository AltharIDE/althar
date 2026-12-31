//! The workspace's workers as the rest of the runtime reads them (`WorkerExecutionPlatform`'s lists,
//! packages/runtime/src/store/plans/workerExecution.ts): each one enrolled, connected now or not, and those a project's work may
//! go to. What decides where agents run asks it here ([`WorkersHere`]), so it is tested without a worker.

use crate::ledger::Seen;
use crate::runs::pool::Connected;
use crate::runs::state::Behind;
use crate::runs::updates::UpdateState;

/// What of this workspace's an update that waits is waiting for in a task's folder there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitsFor {
    /// An agent's work.
    Work,
    /// A command the person runs.
    Commands,
}

impl WaitsFor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Commands => "commands",
        }
    }
}

/// A worker the workspace enrolled, as the workspace has it now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Enrolled {
    pub worker_id: String,
    /// As the person added it, and the SSH address it was set up at, where it was.
    pub name: Option<String>,
    pub ssh: Option<String>,
    /// The projects it may work on.
    pub project_ids: Vec<String>,
    /// When it was last connected: none within for one that never has, and none at all where the workspace can't say.
    pub seen: Option<Option<Seen>>,
    /// The ids of the one-time codes it joined with, while each is kept.
    pub joined_with: Vec<String>,
    /// Where an update asked of it stands, and what of this workspace's it waits for, by the task folder's worktree.
    pub update: Option<UpdateState>,
    pub update_waits_for: Vec<(String, WaitsFor)>,
    /// The task folder its run holds, connected or not, from its start until it says that run ended.
    pub folder_id: Option<String>,
    /// What its connection says of it; none where it isn't connected.
    pub live: Option<Connected>,
    /// Of one not connected and its workspace, the one whose version keeps it from connecting.
    pub refused: Option<Behind>,
}

impl Enrolled {
    pub fn is_connected(&self) -> bool {
        self.live.is_some()
    }

    /// Running a task, or holding one's folder after dropping out in the middle of one.
    pub fn is_busy(&self) -> bool {
        let works = |live: &Connected| live.is_busy || live.running > 0;
        self.folder_id.is_some() || self.live.as_ref().is_some_and(works)
    }

    /// It runs tasks side by side: busy with one, it takes another.
    pub fn is_side_by_side(&self) -> bool {
        self.live.as_ref().is_some_and(|live| live.is_side_by_side)
    }

    /// Of one that runs tasks side by side, it updates now, or was asked to: it takes no task until that is done.
    pub fn is_updating(&self) -> bool {
        // Side by side, it is busy only while it updates.
        let updates = |live: &Connected| live.is_side_by_side && live.is_busy;
        self.live.as_ref().is_some_and(updates)
    }

    /// Whether it was asked to update and hasn't been told: it can still wait on a task's open folder.
    pub fn is_update_pending(&self) -> bool {
        self.update.as_ref().is_some_and(UpdateState::is_pending)
    }

    /// The agents it can run, by id, for any project.
    pub fn providers(&self) -> Vec<String> {
        let live = self.live.iter();
        let ids = live.flat_map(|live| live.capabilities.iter().map(|one| one.provider_id.clone()));
        crate::runs::said::once(ids, usize::MAX)
    }
}

/// A worker connected now that a project's work may go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: Option<String>,
    /// It takes no task now: an older release while one runs or is readied there; any while it updates.
    pub is_busy: bool,
    /// What its connection says of it, with what it offers this project alone.
    pub live: Connected,
}

/// Whether a returning task can join or open again its folder on a worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resume {
    Ready,
    /// Its kept run hasn't connected again yet.
    Away,
}

/// The workspace's workers, as they are listed and judged.
pub trait WorkersHere: Send + Sync {
    /// Every worker enrolled, connected or not, in the order they were; none where the workspace isn't listening for workers. It
    /// reads the disk.
    fn enrolled(&self) -> Option<Vec<Enrolled>>;

    /// The workers connected that may work on a project. It reads the disk.
    fn list(&self, project_id: &str) -> Vec<Listed>;

    fn resume_of(&self, worker_id: &str, folder_id: &str) -> Option<Resume>;

    /// Where a worker may reach the workspace now, `host:port`, best first; none where it takes no workers yet.
    fn addresses(&self) -> Option<Vec<String>>;

    /// Whether the workspace adds workers itself now: it listens as its own authority, or doesn't listen yet.
    fn adds(&self) -> bool;

    /// The release it brings its workers to; none where it names none.
    fn release(&self) -> Option<String>;
}

/// A workspace with no workers, which adds none.
#[derive(Clone, Copy, Debug)]
pub struct NoWorkers;

impl WorkersHere for NoWorkers {
    fn enrolled(&self) -> Option<Vec<Enrolled>> {
        None
    }

    fn list(&self, _: &str) -> Vec<Listed> {
        Vec::new()
    }

    fn resume_of(&self, _: &str, _: &str) -> Option<Resume> {
        None
    }

    fn addresses(&self) -> Option<Vec<String>> {
        None
    }

    fn adds(&self) -> bool {
        false
    }

    fn release(&self) -> Option<String> {
        None
    }
}
