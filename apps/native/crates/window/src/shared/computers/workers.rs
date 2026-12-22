//! The workspace's workers (`shared/computers/useWorkers.ts`), as the load meter's peek and Settings › Computers show
//! them: where each stands, how busy it is against its own number, what it has free, and why it takes no task yet.
//! Read every three seconds while something shows them, and never otherwise; each shares the one reading.

use althar_contract::{
    RepositoryAccess, WorkerReadinessAgent, WorkerReadinessSandbox, WorkerUpdate, WorkspaceWorker,
    WorkspaceWorkerActivity, WorkspaceWorkerTask,
};
use althar_words::words;
use jiff::Timestamp;

use crate::shared::computers::worker_updates::name_of;
use crate::shared::words::ago;

/// Where a worker stands.
// kit: load_meter::WorkerState once the kit is a dependency without GPUI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerState {
    Working,
    Free,
    /// Its own check found its agents' sandbox, or every agent signed in there, can't start, or a repository it can't fetch.
    Unready,
    /// Out of memory or disk space.
    Full,
    Offline,
    Updating,
}

/// A worker, as the load meter's peek lists it.
// kit: load_meter::LoadWorker once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadWorker {
    pub id: String,
    pub name: String,
    pub state: WorkerState,
    /// Its tasks at work, of how many it runs at once; none where it doesn't say.
    pub agents: Option<(u32, u32)>,
    pub cpu: Option<f32>,
    pub memory: Option<f32>,
    /// How long ago it left.
    pub away: Option<String>,
    pub why: Option<String>,
    /// An update of it holds it from new work.
    pub update_next: bool,
}

/// The workspace's tasks at work on a worker: all of them, or from an older workspace, the one it says.
pub fn tasks_of(worker: &WorkspaceWorker) -> &[WorkspaceWorkerTask] {
    match &worker.tasks {
        Some(tasks) => tasks,
        None => worker.task.as_slice(),
    }
}

/// How many tasks a worker runs at once: its number, or one for an older release.
pub fn at_once_of(worker: &WorkspaceWorker) -> u32 {
    let own = worker.at_once.as_ref();
    own.map_or(1, |own| u32::try_from(own.count).unwrap_or(1))
}

fn full(worker: &WorkspaceWorker) -> bool {
    let capacity = worker.capacity.as_ref();
    capacity.is_some_and(|capacity| capacity.free_memory_mib == 0 || capacity.free_disk_mib == 0)
}

/// Its check found its agents' sandbox can't start.
fn sandbox_stops(worker: &WorkspaceWorker) -> bool {
    let readiness = worker.readiness.as_ref();
    readiness
        .is_some_and(|readiness| matches!(readiness.sandbox, WorkerReadinessSandbox::Problem(_)))
}

fn unready(worker: &WorkspaceWorker) -> bool {
    sandbox_stops(worker)
        || failed_starts_of(worker).is_some()
        || cant_fetch_of(worker).next().is_some()
}

/// Where a worker stands.
pub fn worker_state_of(worker: &WorkspaceWorker) -> WorkerState {
    if !worker.connected {
        WorkerState::Offline
    } else if worker.busy || !tasks_of(worker).is_empty() {
        WorkerState::Working
    } else if full(worker) {
        WorkerState::Full
    } else if unready(worker) {
        WorkerState::Unready
    } else {
        WorkerState::Free
    }
}

/// The repositories of a worker's projects its check found it can't fetch from their code host with its own sign-in.
/// None where it fetches each, or hasn't said, as an older worker doesn't.
pub fn cant_fetch_of(worker: &WorkspaceWorker) -> impl Iterator<Item = &RepositoryAccess> {
    let access = worker.access.as_deref().unwrap_or_default();
    access.iter().filter(|access| !access.fetches)
}

/// The agents signed in on a worker, each its check couldn't start. None where any of them starts, none is signed in, or
/// its check hasn't said of one yet. Where the workspace doesn't say who is signed in there, as for a worker it didn't set
/// up, each its check started.
pub fn failed_starts_of(worker: &WorkspaceWorker) -> Option<Vec<&WorkerReadinessAgent>> {
    let started = worker.readiness.as_ref()?.agents.as_ref()?;
    let signed_in: Vec<&String> = match &worker.signed_in {
        None => started.iter().map(|agent| &agent.provider_id).collect(),
        Some(ids) => (ids.iter())
            .filter(|id| worker.providers.contains(id))
            .collect(),
    };
    let failed: Vec<_> = (signed_in.iter())
        .filter_map(|id| started.iter().find(|agent| agent.provider_id == **id))
        .filter(|agent| !agent.starts)
        .collect();
    (!failed.is_empty() && failed.len() == signed_in.len()).then_some(failed)
}

/// A worker as the load meter's peek lists it; `agent_name` names an agent by its id, as this workspace has it.
pub fn load_worker_of(
    worker: &WorkspaceWorker,
    agent_name: impl Fn(&str) -> String,
    now: Timestamp,
) -> LoadWorker {
    let text = &words().app.connections.workers;
    let activity = worker.activity.as_ref();
    let is = |one: WorkspaceWorkerActivity| activity == Some(&one);
    // Readiness is its own: a task's folder kept there reads working to an older workspace's standing, but not here.
    let working = is(WorkspaceWorkerActivity::Working)
        || (!is(WorkspaceWorkerActivity::Idle) && worker_state_of(worker) == WorkerState::Working);
    let state = if !worker.connected {
        WorkerState::Offline
    } else if is(WorkspaceWorkerActivity::Updating)
        || matches!(worker.update, Some(WorkerUpdate::Started(_)))
    {
        WorkerState::Updating
    } else if working {
        WorkerState::Working
    } else if full(worker) {
        WorkerState::Full
    } else if unready(worker) {
        WorkerState::Unready
    } else {
        WorkerState::Free
    };
    let gone = matches!(state, WorkerState::Offline | WorkerState::Updating);
    let left = (worker.seen.iter().flatten()).find_map(|seen| seen.left_at.as_ref());
    let away = left.filter(|_| state == WorkerState::Offline);
    let why = (state == WorkerState::Unready).then(|| {
        if sandbox_stops(worker) {
            return text.sandbox_stops.to_owned();
        }
        if let Some(failed) = failed_starts_of(worker) {
            let names: Vec<_> = (failed.iter())
                .map(|agent| agent_name(&agent.provider_id))
                .collect();
            let names: Vec<_> = names.iter().map(String::as_str).collect();
            return text.could_not_start(&names);
        }
        let repositories: Vec<_> = cant_fetch_of(worker)
            .map(|access| access.repository.as_str())
            .collect();
        text.cant_fetch(&repositories)
    });
    let capacity = worker.capacity.as_ref();
    LoadWorker {
        id: worker.worker_id.clone(),
        name: name_of(worker),
        state,
        agents: (worker.at_once.is_some() && !gone).then(|| {
            let running = u32::try_from(tasks_of(worker).len()).unwrap_or(u32::MAX);
            (running, at_once_of(worker))
        }),
        cpu: capacity
            .and_then(|capacity| capacity.cpu_percent)
            .map(|percent| percent as f32 / 100.),
        memory: capacity.and_then(|capacity| {
            let total = capacity.total_memory_mib? as f32;
            Some((1. - capacity.free_memory_mib as f32 / total).max(0.))
        }),
        away: (away.map(|at| ago(at, now))).filter(|away| !away.is_empty()),
        why,
        // Asked or waiting on its tasks, an update holds it from new work, whatever else it is: Free would say otherwise.
        update_next: !gone
            && matches!(
                worker.update,
                Some(WorkerUpdate::Asked(_) | WorkerUpdate::Waiting(_))
            ),
    }
}
