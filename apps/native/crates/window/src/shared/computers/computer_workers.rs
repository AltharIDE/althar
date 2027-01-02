//! The workspace's workers as Settings › Computers lists them (`useWorkers.ts`): each with its agents, its own number, the
//! tasks and projects there, and what its check found, over where it stands ([`super::workers`]).

use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::keys;
use althar_contract::{
    AgentStatus, WorkerCapacity, WorkerCapacityPlatform, WorkerReadinessSandbox, WorkspaceWorker,
    WorkspaceWorkers,
};
use althar_kit::primitives::WorkerState as KitState;
use althar_kit_setup::AtOnceMachine;
use althar_kit_setup::computers::overview::{
    ComputerAgent, ComputerAtOnce, ComputerCantFetch, ComputerTask, ComputerUnready, ComputerWorker,
};
use althar_words::words;
use indexmap::IndexSet;

use super::polled::Polled;
use super::worker_check::Checked;
use super::worker_updates::name_of;
use super::workers::{WorkerState, cant_fetch_of, tasks_of, worker_state_of};
use crate::model::Scope;
use crate::shared::models::agents::brand_of;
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

/// Where a worker stands, as the kit draws it.
fn drawn_state(state: WorkerState) -> KitState {
    match state {
        WorkerState::Working => KitState::Working,
        WorkerState::Free => KitState::Free,
        WorkerState::Unready => KitState::Unready,
        WorkerState::Full => KitState::Full,
        WorkerState::Offline => KitState::Offline,
        WorkerState::Updating => KitState::Updating,
    }
}

/// The repositories it can't fetch, each with its host, why and what signs in there.
fn cant_fetch(worker: &WorkspaceWorker) -> Vec<ComputerCantFetch> {
    cant_fetch_of(worker)
        .map(|access| ComputerCantFetch {
            repository: access.repository.clone(),
            host: access.host.clone(),
            problem: access.problem.clone().unwrap_or_default(),
            sign_in: access.sign_in.clone(),
        })
        .collect()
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
    let cant_fetch = cant_fetch(worker);
    ComputerWorker {
        id: worker.worker_id.clone(),
        name: name_of(worker),
        kind: capacity.map(worker_kind_of),
        state: drawn_state(worker_state_of(worker)),
        tasks: tasks_of(worker)
            .iter()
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
