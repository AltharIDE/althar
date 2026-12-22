//! The workspace's workers (ADR-103), as Settings › Computers and the load meter's peek show them (`useWorkers.ts`,
//! `GetWorkers`): each worker it enrolled, whether it is connected, how busy it is against its own number (an older
//! release takes one) and the tasks at work there, what it has free, the agents it can run and the projects it may work
//! on. Read every three seconds while one of them shows, and never otherwise.

use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::keys;
use althar_contract::{
    AgentStatus, WorkerCapacity, WorkerCapacityPlatform, WorkerReadinessSandbox, WorkerUpdate,
    WorkspaceWorker, WorkspaceWorkerActivity, WorkspaceWorkers,
};
use althar_kit::primitives::{LoadWorker, WorkerAgents, WorkerState};
use althar_kit_setup::AtOnceMachine;
use althar_kit_setup::computers::overview::{
    ComputerAgent, ComputerAtOnce, ComputerCantFetch, ComputerTask, ComputerUnready, ComputerWorker,
};
use althar_words::words;
use indexmap::IndexSet;
use jiff::Timestamp;

use super::polled::Polled;
use super::worker_check::Checked;
use super::worker_updates::{name_of, tasks_of};
use crate::model::Scope;
use crate::shared::models::agents::brand_of;
use crate::shared::words::ago;
use crate::views::brands::model_mark;

/// The workspace's workers, while something shows them.
pub fn workers(workspace: &Rc<Workspace>, scope: &Scope) -> Polled<WorkspaceWorkers> {
    Polled::new(workspace.clone(), keys::workers, scope)
}

const GIB: i64 = 1024;

/// What a worker has free, from the MiB it reports, as the load meter says memory: 12.4 GB, 640 MB.
pub fn mib_of(mib: i64) -> String {
    let t = words().app.connections.workers;
    if mib >= GIB {
        t.gigabytes((mib as f64 / GIB as f64 * 10.).round() / 10.)
    } else {
        t.megabytes(mib as f64)
    }
}

/// What a worker is, in a line: Linux · arm64 · 16 cores.
pub fn worker_kind_of(capacity: &WorkerCapacity) -> String {
    let t = words().app.connections.workers;
    let platform = match capacity.platform {
        WorkerCapacityPlatform::Linux => t.platform.linux,
        WorkerCapacityPlatform::Macos => t.platform.macos,
        WorkerCapacityPlatform::Windows => t.platform.windows,
    };
    let cores = t.cores(capacity.cpu_cores as f64);
    t.kind(platform, capacity.architecture.as_str(), &cores)
}

/// The repositories of a worker's projects its check found it can't fetch from their code host with its own sign-in: a
/// task of that project there finds none of its code. Empty where it fetches each, or hasn't said.
pub fn cant_fetch_of(worker: &WorkspaceWorker) -> Vec<ComputerCantFetch> {
    worker
        .access
        .iter()
        .flatten()
        .filter(|access| !access.fetches)
        .map(|access| ComputerCantFetch {
            repository: access.repository.clone(),
            host: access.host.clone(),
            problem: access.problem.clone().unwrap_or_default(),
            sign_in: access.sign_in.clone(),
        })
        .collect()
}

/// The agents signed in on a worker, each its check couldn't start, with why where it said: a task placed there finds
/// no agent to run it. None where any of them starts, none is signed in, or its check hasn't said of one yet. Where the
/// workspace doesn't say who is signed in there, as for a worker it didn't set up, each its check started.
pub fn failed_starts_of(worker: &WorkspaceWorker) -> Option<Vec<(String, Option<String>)>> {
    let started = worker.readiness.as_ref()?.agents.as_ref()?;
    let signed_in: Vec<&str> = match &worker.signed_in {
        None => started
            .iter()
            .map(|agent| agent.provider_id.as_str())
            .collect(),
        Some(signed_in) => signed_in
            .iter()
            .filter(|id| worker.providers.contains(id))
            .map(String::as_str)
            .collect(),
    };
    let failed: Vec<(String, Option<String>)> = signed_in
        .iter()
        .filter_map(|id| {
            let checked = started.iter().find(|agent| agent.provider_id == *id)?;
            (!checked.starts).then(|| ((*id).to_owned(), checked.problem.clone()))
        })
        .collect();
    (!failed.is_empty() && failed.len() >= signed_in.len()).then_some(failed)
}

/// What a worker's own check found that stops a task there, in words, with the command its administrator runs: its
/// agents' sandbox, which Runs on greys it out for. None where it starts, or the worker hasn't checked.
pub fn unready_of(worker: &WorkspaceWorker) -> Option<ComputerUnready> {
    let WorkerReadinessSandbox::Problem(sandbox) = &worker.readiness.as_ref()?.sandbox else {
        return None;
    };
    let t = words().app.connections.workers.unready;
    let body = match (sandbox.problem.as_str(), &sandbox.fix) {
        ("NoUserNamespaces", None) => t.namespaces_off,
        ("NoUserNamespaces", Some(_)) => t.namespaces_named,
        ("NoBubblewrap" | "NoSocat", _) => t.lacking,
        _ => t.bubblewrap,
    };
    Some(ComputerUnready {
        title: t.title.to_owned(),
        body: Some(body.to_owned()),
        command: sandbox
            .fix
            .clone()
            .filter(|_| sandbox.problem == "NoUserNamespaces"),
        ..ComputerUnready::default()
    })
}

fn stopped(worker: &WorkspaceWorker) -> bool {
    unready_of(worker).is_some()
        || failed_starts_of(worker).is_some()
        || !cant_fetch_of(worker).is_empty()
}

fn is_full(worker: &WorkspaceWorker) -> bool {
    (worker.capacity.as_ref())
        .is_some_and(|capacity| capacity.free_memory_mib == 0 || capacity.free_disk_mib == 0)
}

/// Where a worker stands: offline; at work, on as many tasks as its number lets; out of memory or disk; not ready,
/// where its check found its sandbox can't start or none of the agents signed in there could; or free.
pub fn worker_state_of(worker: &WorkspaceWorker) -> WorkerState {
    if !worker.connected {
        WorkerState::Offline
    } else if worker.busy || !tasks_of(worker).is_empty() {
        WorkerState::Working
    } else if is_full(worker) {
        WorkerState::Full
    } else if stopped(worker) {
        WorkerState::Unready
    } else {
        WorkerState::Free
    }
}

fn count_of(count: i64) -> u32 {
    u32::try_from(count).unwrap_or_default()
}

/// A worker as Settings › Computers has it. `agent_name` names an agent by its id, as this workspace has it;
/// `reachable`, whether its agents may sign in from this window; `workspace_agents`, the workspace's own.
pub fn computer_worker_of(
    worker: &WorkspaceWorker,
    agent_name: &dyn Fn(&str) -> String,
    reachable: bool,
    workspace_agents: &[AgentStatus],
) -> ComputerWorker {
    let installed = || workspace_agents.iter().filter(|agent| agent.installed);
    let managed = worker.any_project == Some(true);
    let unsupported: Vec<&str> = installed()
        .filter(|agent| worker.connected && managed && !worker.providers.contains(&agent.id))
        .map(|agent| agent.id.as_str())
        .collect();
    let signed_in = worker.signed_in.as_ref();
    let agent = |id: &str| {
        let checked = (worker.readiness.as_ref())
            .and_then(|readiness| readiness.agents.as_ref())
            .and_then(|agents| agents.iter().find(|agent| agent.provider_id == id));
        let is_in = signed_in.map(|signed_in| signed_in.iter().any(|one| one == id));
        // The providers its accounts are signed in to here, which it needs there too.
        let providers: IndexSet<String> = installed()
            .find(|agent| is_in == Some(false) && agent.id == id)
            .into_iter()
            .flat_map(|agent| &agent.accounts)
            .flat_map(|account| account.providers.iter().flatten())
            .map(|provider| provider.name.clone())
            .collect();
        ComputerAgent {
            id: Some(id.to_owned()),
            name: agent_name(id),
            mark: brand_of(id).map(model_mark),
            signed_in: is_in,
            // Whether its check started it, and where not, why in its own words.
            started: checked.map(|checked| checked.starts),
            problem: checked
                .filter(|checked| !checked.starts)
                .and_then(|checked| checked.problem.clone()),
            unsupported: unsupported.contains(&id).then_some(true),
            provider_names: (!providers.is_empty()).then(|| providers.into_iter().collect()),
            ..ComputerAgent::default()
        }
    };
    let capacity = worker.capacity.as_ref();
    let cant_fetch = cant_fetch_of(worker);
    ComputerWorker {
        id: worker.worker_id.clone(),
        name: name_of(worker),
        kind: capacity.map(worker_kind_of),
        state: worker_state_of(worker),
        tasks: tasks_of(worker)
            .into_iter()
            .map(|task| ComputerTask {
                id: task.thread_id.clone(),
                title: task.title.clone(),
                project: task.project.clone(),
            })
            .collect(),
        at_once: worker.at_once.as_ref().map(|at_once| ComputerAtOnce {
            count: count_of(at_once.count),
            own: at_once.own.is_some(),
            machine: AtOnceMachine {
                count: count_of(at_once.machine.count),
                memory: at_once.machine.memory as f64,
                cores: at_once.machine.cores as f64,
            },
        }),
        in_use: (worker.connected && worker.in_use.is_some()).then_some(true),
        memory_free: capacity.map(|capacity| mib_of(capacity.free_memory_mib)),
        disk_free: capacity.map(|capacity| mib_of(capacity.free_disk_mib)),
        agents: worker
            .providers
            .iter()
            .map(String::as_str)
            .chain(unsupported.iter().copied())
            .map(agent)
            .collect(),
        projects: worker
            .projects
            .iter()
            .map(|project| project.name.clone())
            .collect(),
        project_ids: Some(
            worker
                .projects
                .iter()
                .map(|project| project.id.clone())
                .collect(),
        ),
        managed: Some(managed),
        // Its agents sign in over the SSH address it was set up at, from a window that can reach it.
        reachable: Some(reachable && worker.ssh.is_some()),
        // Offline, yet holding a task's folder: it went offline during that task, and keeps it until it says it stopped.
        stranded: Some(!worker.connected && worker.busy),
        away: None,
        unready: unready_of(worker),
        cant_fetch: (!cant_fetch.is_empty()).then_some(cant_fetch),
        release: worker.release.clone(),
        update: None,
    }
}

/// A worker in the load meter's peek, on one line: where it stands from its live activity, its agents at work of its
/// number, the CPU and memory it reports, offline since when, and not ready with why. Never as one task: it runs as many
/// as its number.
pub fn load_worker_of(
    worker: &WorkspaceWorker,
    agent_name: &dyn Fn(&str) -> String,
    now: Timestamp,
) -> LoadWorker {
    let t = words().app.connections.workers;
    let capacity = worker.capacity.as_ref();
    // Readiness is its own: a task's folder kept there reads working to an older workspace's standing, but not here.
    let working = match &worker.activity {
        Some(WorkspaceWorkerActivity::Working) => true,
        Some(WorkspaceWorkerActivity::Idle) => false,
        _ => worker_state_of(worker) == WorkerState::Working,
    };
    let state = if !worker.connected {
        WorkerState::Offline
    } else if worker.activity == Some(WorkspaceWorkerActivity::Updating)
        || matches!(worker.update, Some(WorkerUpdate::Started(_)))
    {
        WorkerState::Updating
    } else if working {
        WorkerState::Working
    } else if is_full(worker) {
        WorkerState::Full
    } else if stopped(worker) {
        WorkerState::Unready
    } else {
        WorkerState::Free
    };
    let away = (state == WorkerState::Offline)
        .then(|| worker.seen.as_ref()?.as_ref()?.left_at.as_deref())
        .flatten()
        .map(|left| ago(left, now))
        .filter(|away| !away.is_empty());
    let why = (state == WorkerState::Unready).then(|| {
        if unready_of(worker).is_some() {
            return t.sandbox_stops.to_owned();
        }
        if let Some(failed) = failed_starts_of(worker) {
            let names: Vec<String> = failed.iter().map(|(id, _)| agent_name(id)).collect();
            return t.could_not_start(&names.iter().map(String::as_str).collect::<Vec<_>>());
        }
        let cant = cant_fetch_of(worker);
        t.cant_fetch(
            &cant
                .iter()
                .map(|one| one.repository.as_str())
                .collect::<Vec<_>>(),
        )
    });
    let here = !matches!(state, WorkerState::Offline | WorkerState::Updating);
    LoadWorker {
        id: worker.worker_id.clone(),
        name: name_of(worker),
        state,
        agents: (worker.at_once.as_ref())
            .filter(|_| here)
            .map(|at_once| WorkerAgents {
                running: tasks_of(worker).len() as u32,
                at_once: count_of(at_once.count),
            }),
        cpu: capacity
            .and_then(|capacity| capacity.cpu_percent)
            .map(|percent| percent as f32 / 100.),
        memory: capacity.and_then(|capacity| {
            let total = capacity.total_memory_mib?;
            Some((1. - capacity.free_memory_mib as f32 / total as f32).max(0.))
        }),
        away,
        why,
        // Asked or waiting on its tasks, an update holds it from new work, whatever else it is.
        update_next: here
            && matches!(
                worker.update,
                Some(WorkerUpdate::Asked(_) | WorkerUpdate::Waiting(_))
            ),
    }
}

/// What the last Check again came to, where that is no change.
fn note_of(check: &Checked, name: &str) -> String {
    let t = words().app.connections.worker_check;
    match check {
        Checked::Failed => t.failed(name),
        Checked::Unsaid => t.unsaid(name),
        _ => t.still_fails.to_owned(),
    }
}

/// A worker with Check again's press as it stands on its problem, and on each agent signed in there that couldn't
/// start: under way, or what it found where that is no change.
pub fn with_check(mut shown: ComputerWorker, check: Option<&Checked>) -> ComputerWorker {
    let Some(check) = check else {
        return shown;
    };
    let checking = matches!(check, Checked::Checking);
    let note = || (!checking).then(|| note_of(check, &shown.name));
    if let Some(unready) = &mut shown.unready {
        unready.checking = checking.then_some(true);
        unready.note = note();
    }
    if !matches!(check, Checked::Sandbox(_)) {
        for agent in &mut shown.agents {
            if agent.signed_in == Some(true) && agent.started == Some(false) {
                agent.checking = checking.then_some(true);
                agent.note = note();
            }
        }
    }
    shown
}
