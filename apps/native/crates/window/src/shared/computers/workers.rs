//! The workspace's workers as Settings › Computers and the load popover show them (`shared/computers/useWorkers.ts`): where
//! each stands, what it has free, and what its own check found that stops a task there.

use althar_contract::{WorkerCapacity, WorkerReadinessSandbox, WorkspaceWorker};
use althar_words::words;

use super::worker_updates::tasks_of;

/// Where a worker stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Working,
    Free,
    /// Not ready: its check found what stops a task there.
    Unready,
    /// Out of memory or disk.
    Full,
    Offline,
}

/// A repository of its projects it can't fetch from its code host with its own sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CantFetch {
    pub repository: String,
    pub host: Option<String>,
    pub problem: String,
    pub sign_in: Option<Vec<String>>,
}

/// What a worker's own check found that stops a task there, in words, with the command its administrator runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unready {
    pub title: String,
    pub body: String,
    pub command: Option<String>,
}

/// The repositories its check found it can't fetch: a task of that project there finds none of its code. None where it
/// fetches each, or hasn't said, as an older worker doesn't.
pub fn cant_fetch_of(worker: &WorkspaceWorker) -> Vec<CantFetch> {
    worker
        .access
        .iter()
        .flatten()
        .filter(|access| !access.fetches)
        .map(|access| CantFetch {
            repository: access.repository.clone(),
            host: access.host.clone(),
            problem: access.problem.clone().unwrap_or_default(),
            sign_in: access.sign_in.clone(),
        })
        .collect()
}

/// Whether none of the agents signed in there starts: a task placed there finds no agent to run it. Where the workspace
/// doesn't say who is signed in, as for a worker it didn't set up, each its check started.
pub fn starts_no_agent(worker: &WorkspaceWorker) -> bool {
    let Some(started) = worker
        .readiness
        .as_ref()
        .and_then(|readiness| readiness.agents.as_ref())
    else {
        return false;
    };
    let signed_in: Vec<&str> = match &worker.signed_in {
        None => started
            .iter()
            .map(|agent| agent.provider_id.as_str())
            .collect(),
        Some(ids) => ids
            .iter()
            .filter(|id| worker.providers.contains(id))
            .map(String::as_str)
            .collect(),
    };
    !signed_in.is_empty()
        && signed_in.iter().all(|id| {
            started
                .iter()
                .any(|agent| agent.provider_id == *id && !agent.starts)
        })
}

/// Its agents' sandbox, where its check found it can't start; none where it starts, or the worker hasn't checked.
pub fn unready_of(worker: &WorkspaceWorker) -> Option<Unready> {
    let WorkerReadinessSandbox::Problem(sandbox) = &worker.readiness.as_ref()?.sandbox else {
        return None;
    };
    let t = &words().app.connections.workers.unready;
    let (body, command) = match (sandbox.problem.as_str(), &sandbox.fix) {
        ("NoUserNamespaces", None) => (t.namespaces_off, None),
        ("NoUserNamespaces", Some(fix)) => (t.namespaces_named, Some(fix.clone())),
        ("NoBubblewrap" | "NoSocat", _) => (t.lacking, None),
        _ => (t.bubblewrap, None),
    };
    Some(Unready {
        title: t.title.to_owned(),
        body: body.to_owned(),
        command,
    })
}

pub fn standing_of(worker: &WorkspaceWorker) -> Standing {
    let out_of_room = worker
        .capacity
        .as_ref()
        .is_some_and(|capacity| capacity.free_memory_mib == 0 || capacity.free_disk_mib == 0);
    if !worker.connected {
        Standing::Offline
    } else if worker.busy || !tasks_of(worker).is_empty() {
        Standing::Working
    } else if out_of_room {
        Standing::Full
    } else if unready_of(worker).is_some()
        || starts_no_agent(worker)
        || !cant_fetch_of(worker).is_empty()
    {
        Standing::Unready
    } else {
        Standing::Free
    }
}

/// What a worker has free, from the MiB it reports, as the load meter says memory: 12.4 GB, 640 MB.
pub fn mib_of(mib: i64) -> String {
    let t = &words().app.connections.workers;
    if mib >= 1024 {
        t.gigabytes((mib as f64 / 1024. * 10.).round() / 10.)
    } else {
        t.megabytes(mib as f64)
    }
}

/// What a worker is, in a line: Linux · arm64 · 16 cores.
pub fn kind_of(capacity: &WorkerCapacity) -> String {
    let t = &words().app.connections.workers;
    let platform = match capacity.platform.as_str() {
        "macos" => t.platform.macos,
        "windows" => t.platform.windows,
        _ => t.platform.linux,
    };
    t.kind(
        platform,
        capacity.architecture.as_str(),
        &t.cores(capacity.cpu_cores as f64),
    )
}
