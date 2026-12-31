//! A run open on a worker, as the workspace reaches it: a task's folder there, what works in it, its files, its changes since a
//! commit, and its branch's push. The same through every stream of a run its worker keeps through a dropped connection: it reaches
//! the worker by the stream that has it now, and says it is away while none does.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use prost::Message;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::protocol::wire::{self, agent_home_frame};
use crate::runs::checkout::{
    held_for, is_branch_name, is_object_id, is_remote_header, is_remote_url,
};
use crate::runs::commands::{MOST_CHUNK, Managed, Outcome, Starts};
use crate::runs::outbox::Outbox;
use crate::runs::pool::Pool;
use crate::runs::received::Part;
use crate::runs::settled::{Refused, Settled};
use crate::runs::state::{Phase, Snapshot, Stream};

/// What a kept run's process says while no stream has it.
pub const AWAY: &str = "The worker isn’t connected now. The task carries on there, and the workspace takes it up again once it’s back.";
/// Why a run kept through a dropped connection ended: its worker came back without it, as after it restarted.
pub const KEPT_RUN_GONE: &str = "The worker came back without the task’s folder it kept, as after it restarted: what ran there stopped.";
const NOT_ITS: &str = "The worker agent no longer owns this run.";
/// How long the workspace waits for a worker's push of a task's branch: a minute more than the worker gives it.
const PUSHED_WITHIN: Duration = Duration::from_mins(11);
pub(crate) const SNAPSHOT_WITHIN: Duration = Duration::from_mins(1);

const MOST_SKILL_BYTES: usize = 8 * 1024 * 1024;
const MOST_SKILL_FILES: usize = 512;

/// How a run ended, as its worker says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exit {
    pub outcome: Outcome,
    pub code: Option<u8>,
    /// What the worker said of it, as where it couldn't launch the agent once the run was ready.
    pub problem: String,
}

/// How a setup went in a repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupResult {
    pub code: u32,
    pub timed_out: bool,
    /// The end of what it printed.
    pub output: Vec<u8>,
}

/// How a run's setup went: in its one repository, or in each of a set's by its folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupReport {
    One(SetupResult),
    Each(Vec<(String, SetupResult)>),
}

/// What a task's folder kept on its worker has set aside that its workspace hasn't taken yet, as a run opens it: it stays there until
/// the workspace has it and deletes its ref in the folder, so one that never came is said again as the folder next opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetAside {
    /// The repository of a set it is in.
    pub folder_id: Option<String>,
    /// The run that set it aside.
    pub run_id: String,
    pub commit: String,
}

/// Where a task's folder kept on its worker keeps what it had that its workspace didn't, as the run opened it.
pub fn set_aside_ref(run_id: &str) -> String {
    format!("refs/althar/set-aside/{run_id}")
}

/// What a run's worker lets its workspace do in its folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a thing its release does"
)]
pub struct Offers {
    /// It sends what is staged there with its changes.
    pub index: bool,
    pub file_reads: bool,
    pub file_parts: bool,
    pub file_writes: bool,
    /// It lists folders, and reads and writes at a repository set's own folder.
    pub folder_files: bool,
    /// It takes refs the workspace brings into its checkout.
    pub ref_puts: bool,
    /// It is its task's own folder, on a worker that pushes the task's branch from it.
    pub pushes: bool,
}

/// What is known of a run from when it was ready.
#[derive(Clone, Debug)]
pub struct Facts {
    pub workspace_path: String,
    pub tool_port: Option<u16>,
    pub setup: Option<SetupReport>,
    /// Opened as its task's folder kept there from an earlier run: its setup wasn't run again.
    pub is_kept_folder: bool,
    pub set_aside: Vec<SetAside>,
    pub skills_path: Option<String>,
    /// The MCP servers its worker starts itself, each by its name and program.
    pub local_mcp: Vec<(String, String)>,
    pub repositories: HashSet<String>,
    pub offers: Offers,
}

/// Changes of a folder since a commit.
#[derive(Clone, Debug)]
pub struct Patch {
    pub tree: String,
    pub head: String,
    pub patch: Part,
    /// Its commits the workspace lacked.
    pub commits: Part,
    /// Its patch is against its head's tree, not the base's: what its commits carry doesn't come twice.
    pub from_head: bool,
    /// What is staged there, against the base's tree: its tree and the patch.
    pub index: Option<(String, Part)>,
}

/// What changes are asked for.
#[derive(Clone, Debug, Default)]
pub struct Asks {
    pub base_tree: String,
    pub base_head: String,
    /// A repository of a set, or a helper with a copy of its own; empty for a run's one repository.
    pub folder_id: String,
    pub index: bool,
    /// Commits the workspace holds already, as the project's main a branch merged in: left out of what comes.
    pub holds: Vec<String>,
}

/// A commit of a task's folder pushed to its code host from the worker, as the task's branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Push {
    /// The repository of a set it is pushed from; empty for a task of one repository.
    pub folder_id: String,
    /// The code host's address, never with a credential in it.
    pub url: String,
    /// The sign-in the workspace lends for the push alone: one header git sends. None, the worker's own.
    pub header: Option<String>,
    pub commit: String,
    pub branch: String,
    /// The commit the branch must still be on there for this to replace it (empty: it mustn't be there yet); none, never forced.
    pub lease: Option<String>,
}

/// A file of a skill an agent is given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillFile {
    pub path: String,
    pub data: Vec<u8>,
    pub executable: bool,
}

pub(crate) fn skill_bundle(skills: &[SkillFile]) -> Result<Vec<u8>, Refused> {
    let size: usize = skills
        .iter()
        .map(|one| one.path.len() + one.data.len())
        .sum();
    let too_large = || Refused::new("The selected skills are too large for the worker.");
    if skills.is_empty() || skills.len() > MOST_SKILL_FILES || size > MOST_SKILL_BYTES {
        return Err(too_large());
    }
    let files = skills.iter().map(|one| wire::AgentSkillFile {
        path: one.path.clone(),
        data: one.data.clone(),
        executable: one.executable,
    });
    let files = files.collect();
    let bytes = wire::AgentSkillFiles { files }.encode_to_vec();
    if bytes.len() > MOST_SKILL_BYTES {
        return Err(too_large());
    }
    Ok(bytes)
}

/// A run open on a worker. Let go of, it goes on: it is stopped by `stop` alone.
#[derive(Clone)]
pub struct Process {
    pub(crate) pool: Pool,
    pub worker_id: String,
    pub run_id: String,
    pub facts: Arc<Facts>,
    pub exit: Settled<Exit>,
    /// What its own agent prints, once taken; a folder with no agent of its own prints nothing.
    pub(crate) output: Arc<Mutex<Option<mpsc::Receiver<Bytes>>>>,
}

impl std::fmt::Debug for Process {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Process")
            .field("worker_id", &self.worker_id)
            .field("run_id", &self.run_id)
            .finish_non_exhaustive()
    }
}

impl Process {
    /// What the run's own agent prints, for the one that reads it: its worker waits while it isn't read.
    pub fn take_output(&self) -> Option<mpsc::Receiver<Bytes>> {
        let mut output = self.output.lock().unwrap_or_else(PoisonError::into_inner);
        output.take()
    }

    /// Whether it is this worker's still, on a stream of it now.
    pub fn owns_run(&self) -> bool {
        self.pool
            .with(|state, on| state.owns(on, &self.worker_id, &self.run_id))
    }

    /// Whether its worker keeps it while no stream has it.
    pub fn is_away(&self) -> bool {
        self.pool.with(|state, _| {
            let kept = state.kept.get(&self.run_id);
            kept.is_some_and(|kept| kept.stream.is_none())
        })
    }

    /// Starts something in its folder.
    pub async fn start(&self, starts: Starts) -> Result<Managed, Refused> {
        if self.is_away() {
            return Err(Refused::new(AWAY));
        }
        let folder = self.facts.workspace_path.rsplit_once('/');
        let folder = folder.map_or("", |(folder, _)| folder);
        self.pool
            .start_in(&self.worker_id, &self.run_id, folder, starts)
            .await
    }

    pub(crate) fn outbox(&self, why_not: &str) -> Result<Outbox, Refused> {
        self.pool.with(|state, on| {
            let id = state.stream_running(on, &self.worker_id, &self.run_id, why_not)?;
            let stream = state.streams.get(&id);
            stream
                .map(|stream| stream.out.clone())
                .ok_or_else(|| Refused::new(why_not))
        })
    }

    /// Writes to the run's own agent. One kept with none of its own lets it go while its worker is away.
    pub async fn write(&self, bytes: &[u8]) -> Result<(), Refused> {
        if self.is_away() {
            return Ok(());
        }
        for data in bytes.chunks(MOST_CHUNK) {
            let out = self.outbox(NOT_ITS)?;
            let turn = out.turn().await.ok_or_else(|| Refused::new(NOT_ITS))?;
            let input = wire::AgentRunBytes {
                run_id: self.run_id.clone(),
                data: data.to_vec(),
            };
            out.say_in(turn, agent_home_frame::Payload::Input(input));
        }
        Ok(())
    }

    /// Stops it, its folder closed: how it ended, as its worker confirms. One whose worker is away ends here, and its worker stops it
    /// as its next stream says it kept it.
    pub async fn stop(&self) -> Result<Exit, Refused> {
        self.pool.with(|state, _| {
            let on = state.stream_with(&self.worker_id, &self.run_id);
            if let Some(id) = on {
                state.stop(id);
            } else if state.kept.contains_key(&self.run_id) {
                state.lose_kept(&self.run_id, &Refused::new(AWAY));
            }
        });
        self.exit.known_then().await
    }

    /// Lets its stream go without stopping it: a folder its worker keeps, taken up again as its next stream says it kept it. For a
    /// folder with nothing running in it whose worker is to update.
    pub fn release(&self) {
        self.pool.with(|state, _| {
            let id = state.stream_with(&self.worker_id, &self.run_id);
            let stream = id.and_then(|id| state.streams.get(&id).map(|stream| (id, stream)));
            let found = stream.and_then(|(id, stream)| stream.run().map(|run| (id, run)));
            let Some((id, run)) = found else {
                return;
            };
            if !run.keeps || run.phase != Phase::Running {
                return;
            }
            if state.awaits_update(&self.worker_id)
                && let Some(update) = state.updates.get_mut(&self.worker_id)
            {
                update.released = true;
            }
            state.later(move |pool| pool.end(id, LOST));
        });
    }

    /// Its changes since a commit: its commits but what the workspace holds already, and its patch against its head's tree where
    /// that's a new commit. One asking at a time.
    pub async fn read_patch(&self, asks: Asks) -> Result<Patch, Refused> {
        if asks.index && !self.facts.offers.index {
            let why = "Update this worker to copy its staged files.";
            return Err(Refused::new(why));
        }
        let unread = "The worker cannot check that folder now.";
        let (answer, answered) = oneshot::channel();
        self.pool.with(|state, on| {
            let id = state.stream_running(on, &self.worker_id, &self.run_id, unread)?;
            let stream = state.streams.get_mut(&id);
            let Some(run) = stream.and_then(Stream::run_mut) else {
                return Err(Refused::new(unread));
            };
            let is_whole = is_object_id(&asks.base_tree) && is_object_id(&asks.base_head);
            if run.snapshot.is_some() || !is_whole {
                return Err(Refused::new(unread));
            }
            let is_its = match asks.folder_id.as_str() {
                "" => run.repositories.is_empty(),
                id => run.repositories.contains(id) || run.owns_checkout(id),
            };
            if !is_its {
                let why = "This run does not own that repository.";
                return Err(Refused::new(why));
            }
            let holds = held_for(&asks.holds, &asks.base_head);
            run.snapshot = Some(Snapshot {
                base_head: asks.base_head.clone(),
                base_tree: asks.base_tree.clone(),
                folder_id: asks.folder_id.clone(),
                index: asks.index,
                holds: !holds.is_empty(),
                answer: Some(answer),
                until: Instant::now() + SNAPSHOT_WITHIN,
                is_arriving: false,
            });
            let request = wire::AgentSnapshotRequest {
                run_id: self.run_id.clone(),
                base_tree: asks.base_tree,
                base_head: asks.base_head,
                workspace_id: asks.folder_id,
                capture_index: asks.index,
                holds,
                patch_from_head: true,
            };
            state.say(id, agent_home_frame::Payload::Snapshot(request));
            Ok(())
        })?;
        answered.await.unwrap_or_else(|_| Err(Refused::new(LOST)))
    }

    /// Pushes a commit of its task's folder to the code host as the task's branch: done once the host has it, or git's words, to show.
    pub async fn push_branch(&self, push: Push) -> Result<(), Refused> {
        let refused = |why: &str| Err(Refused::new(why));
        if self.is_away() {
            return refused(AWAY);
        }
        let push_id = crate::new_id("wbp").map_err(|error| Refused::new(error.message))?;
        let (answer, answered) = oneshot::channel();
        self.pool.with(|state, on| {
            let id = state.stream_running(on, &self.worker_id, &self.run_id, NOT_ITS)?;
            let stream = state.streams.get_mut(&id);
            let Some(run) = stream.and_then(Stream::run_mut) else {
                return refused(NOT_ITS);
            };
            let is_its = match push.folder_id.as_str() {
                "" => run.repositories.is_empty(),
                id => run.repositories.contains(id),
            };
            if !is_its {
                return refused("This run does not own that repository.");
            }
            if !is_remote_url(&push.url) {
                return refused("That isn’t an address a worker pushes to.");
            }
            if !push.header.as_deref().is_none_or(is_remote_header) {
                return refused("That isn’t a sign-in a worker’s git sends.");
            }
            let is_lease = |lease: &str| lease.is_empty() || is_object_id(lease);
            if !is_object_id(&push.commit) || !push.lease.as_deref().is_none_or(is_lease) {
                return refused("That isn’t a commit a worker pushes.");
            }
            if !is_branch_name(&push.branch) {
                return refused("That isn’t a branch a worker pushes to.");
            }
            run.pushes.insert(push_id.clone(), answer);
            let says = wire::AgentBranchPush {
                run_id: self.run_id.clone(),
                push_id: push_id.clone(),
                workspace_id: push.folder_id,
                url: push.url,
                header: push.header.unwrap_or_default(),
                commit: push.commit,
                branch: push.branch,
                leased: push.lease.is_some(),
                lease: push.lease.unwrap_or_default(),
            };
            state.say(id, agent_home_frame::Payload::BranchPush(says));
            Ok(())
        })?;
        // One its worker says too late is as good as unasked: its stream ends for it, as for any answer nobody asked for.
        match tokio::time::timeout(PUSHED_WITHIN, answered).await {
            Ok(said) => said.unwrap_or_else(|_| Err(Refused::new(LOST))),
            Err(_) => {
                self.pool.with(|state, _| {
                    let id = state.stream_with(&self.worker_id, &self.run_id);
                    let stream = id.and_then(|id| state.streams.get_mut(&id));
                    if let Some(run) = stream.and_then(Stream::run_mut) {
                        run.pushes.remove(&push_id);
                    }
                });
                refused("The worker didn’t say whether it pushed the task’s branch in time.")
            }
        }
    }
}

/// Why a run on a stream that ended has no more to say.
pub(crate) const LOST: &str =
    "The worker connection closed before it confirmed the agent had stopped.";
