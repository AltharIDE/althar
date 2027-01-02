//! Which of a project's workers can take a task, and why one can't (packages/contracts/src/workers/workerPlacement.ts; the refusals
//! of packages/runtime/src/workspace/workers/taskPlaces.ts): judged as Runs on judges them, over the same list
//! ([`crate::workers::available`]), so a plan's acceptance, a draft's launch and a move give one answer.

use althar_kit::errors::{ErrorCode, PlacementRefusedWhy as Why};
use althar_rt_store::ActError;
use althar_rt_workers::placement::name_of;
use althar_rt_workers::runs::said::Platform;
use althar_wire::generated::{
    ProjectWorker, WorkerCapacityPlatform, WorkerReadiness, WorkerReadinessSandbox,
};

/// How many repositories a task on a worker may change.
const REPOSITORIES: i64 = 8;

/// Less free disk than this, and a task's checkout and setup may not fit.
const DISK_MIB: i64 = 2_048;

/// A worker no project lists now, as a refusal names it.
const THAT_WORKER: &str = "That worker";

/// A task's lead, as its plan has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lead<'a> {
    pub agent_id: &'a str,
    pub model: Option<&'a str>,
}

/// What of a plan says where it can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Requirements<'a> {
    pub workspace_only: bool,
    /// It only reads, as a review of a pull request.
    pub reads: bool,
    /// It works Local, in the person's own checkout.
    pub is_local: bool,
    pub repositories: i64,
    /// Who leads it; none where its plan has nobody implement it.
    pub lead: Option<Lead<'a>>,
}

/// Why a task doesn't run where it was asked to, and what its words name (`Placement`).
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub why: Why,
    pub name: Option<String>,
    /// How many repositories it has, and the most a worker takes.
    pub count: Option<(i64, i64)>,
    pub free_mib: Option<i64>,
    pub model: Option<String>,
    pub problem: Option<String>,
    /// What it can't fetch, from which host, and the commands that sign its git in there.
    pub fetch: Option<(String, Option<String>, Option<Vec<String>>)>,
}

impl Refusal {
    /// For this alone, of no worker.
    pub fn of(why: Why) -> Self {
        Self {
            why,
            name: None,
            count: None,
            free_mib: None,
            model: None,
            problem: None,
            fetch: None,
        }
    }

    fn by(why: Why, name: &str) -> Self {
        Self {
            name: Some(name.to_owned()),
            ..Self::of(why)
        }
    }

    /// As a call refuses what it isn't given (`placementRefused`).
    pub fn refused(self) -> ActError {
        let (repository, host, sign_in) = match self.fetch {
            None => (None, None, None),
            Some((repository, host, sign_in)) => (Some(repository), host, sign_in),
        };
        ActError::Called {
            reason: "Invalid",
            code: Box::new(ErrorCode::PlacementRefused {
                why: self.why,
                name: self.name,
                count: self.count.map(|(count, _)| count),
                most: self.count.map(|(_, most)| most),
                free_mib: self.free_mib.map(|free| free as f64),
                model: self.model,
                problem: self.problem,
                workspace: None,
                repository,
                host,
                sign_in,
            }),
        }
    }
}

fn too_many(count: i64, most: i64) -> Option<(i64, i64)> {
    (count == 0 || count > most).then_some((count, most))
}

/// Why no worker can take a task, whichever worker: what its plan is, not what any worker has (`workerPlanUnfit`).
pub fn plan_unfit(plan: &Requirements<'_>) -> Option<Refusal> {
    let of = |why| Some(Refusal::of(why));
    if plan.workspace_only {
        return of(Why::Workspace);
    }
    if plan.reads {
        return of(Why::Review);
    }
    if plan.is_local {
        return of(Why::Local);
    }
    if let Some(count) = too_many(plan.repositories, REPOSITORIES) {
        return Some(Refusal {
            count: Some(count),
            ..Refusal::of(Why::Repositories)
        });
    }
    plan.lead.is_none().then(|| Refusal::of(Why::Lead))
}

/// A worker as the window names it: as the person added it, where they did; else by its system and the end of its id.
pub fn called(worker: &ProjectWorker) -> String {
    let platform = worker.capacity.as_ref().and_then(|one| match one.platform {
        WorkerCapacityPlatform::Macos => Some(Platform::Macos),
        WorkerCapacityPlatform::Windows => Some(Platform::Windows),
        _ => None,
    });
    let named = worker.name.clone();
    named.unwrap_or_else(|| name_of(&worker.worker_id, platform))
}

/// How many repositories a worker takes of a task its lead leads (`workerRepositoryLimit`).
pub fn repository_limit(worker: &ProjectWorker, lead: Option<Lead<'_>>) -> i64 {
    let sets = worker.multi_repo_providers.as_deref().unwrap_or_default();
    let takes = lead.is_some_and(|lead| sets.iter().any(|one| one == lead.agent_id));
    if takes { REPOSITORIES } else { 1 }
}

fn sandbox_unfit(readiness: &WorkerReadiness, name: &str) -> Option<Refusal> {
    match &readiness.sandbox {
        WorkerReadinessSandbox::Problem(sandbox) => Some(Refusal {
            problem: Some(sandbox.problem.clone()),
            ..Refusal::by(Why::Sandbox, name)
        }),
        _ => None,
    }
}

/// Why a worker can't start an agent now (`workerAgentUnfit`).
fn agent_unfit(
    worker: &ProjectWorker,
    readiness: &WorkerReadiness,
    (agent_id, name): (&str, &str),
) -> Option<Refusal> {
    if !worker.providers.iter().any(|one| one == agent_id) {
        return Some(Refusal::by(Why::Agent, name));
    }
    let signed_in = worker.signed_in.as_ref();
    if signed_in.is_some_and(|all| !all.iter().any(|one| one == agent_id)) {
        return Some(Refusal::by(Why::SignedOut, name));
    }
    let agents = readiness.agents.as_deref().unwrap_or_default();
    let started = agents.iter().find(|one| one.provider_id == agent_id);
    if started.is_some_and(|one| one.starts) {
        return None;
    }
    Some(Refusal {
        problem: started.and_then(|one| one.problem.clone()),
        ..Refusal::by(Why::AgentStarts, name)
    })
}

/// Why a worker can't take a task; none where it can (`workerUnfit`). `chosen`, the person picked it by name: one with no room now
/// takes it anyway, the task waiting in Up next for it; only a pick of any free worker passes over it.
pub fn worker_unfit(
    worker: Option<&ProjectWorker>,
    lead: Option<Lead<'_>>,
    repositories: i64,
    chosen: bool,
) -> Option<Refusal> {
    let Some(worker) = worker else {
        return Some(Refusal::by(Why::Gone, THAT_WORKER));
    };
    let name = called(worker);
    let by = |why| Some(Refusal::by(why, &name));
    if worker.offline.is_some() {
        return by(Why::Gone);
    }
    if worker.busy && !chosen {
        return by(Why::Busy);
    }
    let capacity = worker.capacity.as_ref();
    if capacity.is_some_and(|one| one.free_disk_mib == 0 || one.free_memory_mib == 0) {
        return by(Why::Full);
    }
    // What its own check found: work goes only where it found the sandbox starts, which every agent there runs in.
    let Some(readiness) = &worker.readiness else {
        return by(Why::Unchecked);
    };
    if let Some(refusal) = sandbox_unfit(readiness, &name) {
        return Some(refusal);
    }
    if let Some(free) = capacity
        .map(|one| one.free_disk_mib)
        .filter(|free| *free < DISK_MIB)
    {
        return Some(Refusal {
            free_mib: Some(free),
            ..Refusal::by(Why::Disk, &name)
        });
    }
    if !readiness.tools.iter().any(|tool| tool.name == "git") {
        return by(Why::Git);
    }
    let access = worker.access.as_deref().unwrap_or_default();
    if let Some(refused) = access.iter().find(|one| !one.fetches) {
        return Some(Refusal {
            problem: Some(refused.problem.clone().unwrap_or_default()),
            fetch: Some((
                refused.repository.clone(),
                refused.host.clone(),
                refused.sign_in.clone(),
            )),
            ..Refusal::by(Why::Fetch, &name)
        });
    }
    let Some(lead) = lead else {
        return Some(Refusal::of(Why::Lead));
    };
    if let Some(refusal) = agent_unfit(worker, readiness, (lead.agent_id, &name)) {
        return Some(refusal);
    }
    let count = too_many(repositories, repository_limit(worker, Some(lead)))?;
    Some(Refusal {
        count: Some(count),
        ..Refusal::by(Why::Repositories, &name)
    })
}

/// The lead's model, where a worker's agent doesn't offer it there: the person picks one it does (`workerModelUnfit`).
pub fn model_unfit(worker: &ProjectWorker, lead: Lead<'_>) -> Option<Refusal> {
    let model = lead.model?;
    let readiness = worker.readiness.as_ref()?;
    let offered = (readiness.models.iter()).find(|one| one.provider_id == lead.agent_id)?;
    // By its id, or by its id and name as a plan may keep it. One that hasn't said takes any.
    let is_it = |id: &str| {
        let rest = model.strip_prefix(id);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    if offered.models.is_empty() || offered.models.iter().any(|one| is_it(&one.id)) {
        return None;
    }
    Some(Refusal {
        model: Some(model.to_owned()),
        ..Refusal::by(Why::Model, &called(worker))
    })
}

/// The worker a pick of any free one takes: a current report of its resources first, then the most free memory, disk and CPUs,
/// and the first by its id of two alike.
pub fn automatic<'a>(
    workers: &'a [ProjectWorker],
    lead: Option<Lead<'_>>,
    repositories: i64,
) -> Option<&'a ProjectWorker> {
    let has = |worker: &ProjectWorker| {
        worker.capacity.as_ref().map_or((-1, -1, -1), |one| {
            (one.free_memory_mib, one.free_disk_mib, one.cpu_cores)
        })
    };
    let fit = workers
        .iter()
        .filter(|worker| worker_unfit(Some(worker), lead, repositories, false).is_none());
    fit.min_by(|a, b| {
        let by_id = a.worker_id.cmp(&b.worker_id);
        has(b).cmp(&has(a)).then(by_id)
    })
}

/// The worker a task goes to, of those a project has now: the one `asked` by its id, or any free one; or why it can't
/// (`placeOn`, packages/runtime/src/workflow/plans/plans.ts).
pub fn place_of<'a>(
    workers: &'a [ProjectWorker],
    plan: &Requirements<'_>,
    asked: Asked<'_>,
) -> Result<&'a ProjectWorker, Box<Refusal>> {
    let (worker, chosen) = match asked {
        Asked::AnyFree => (automatic(workers, plan.lead, plan.repositories), false),
        Asked::Named(id) => (workers.iter().find(|one| one.worker_id == id), true),
    };
    if let Some(refusal) = plan_unfit(plan) {
        return Err(refusal.into());
    }
    if worker.is_none() && !chosen {
        return Err(Refusal::of(Why::NoneFree).into());
    }
    // Picked by name, a worker with no room now takes it anyway: it waits in Up next for the worker.
    if let Some(refusal) = worker_unfit(worker, plan.lead, plan.repositories, chosen) {
        return Err(refusal.into());
    }
    let worker = worker.ok_or_else(|| Refusal::of(Why::NoneFree))?;
    match plan.lead.and_then(|lead| model_unfit(worker, lead)) {
        Some(refusal) => Err(refusal.into()),
        None => Ok(worker),
    }
}

/// How many repositories a task started on a worker may change, its plan not made yet: as many as the one named takes, or the most
/// any free one does; or why none can take it (`StartTask`, packages/runtime/src/api/plans.ts).
pub fn started_on(
    workers: &[ProjectWorker],
    lead: Option<Lead<'_>>,
    asked: Asked<'_>,
) -> Result<i64, Box<Refusal>> {
    let Asked::Named(id) = asked else {
        let free = workers
            .iter()
            .filter(|one| worker_unfit(Some(one), lead, 1, false).is_none());
        let most = free.map(|one| repository_limit(one, lead)).max();
        return most.ok_or_else(|| Refusal::of(Why::NoneFree).into());
    };
    let worker = workers.iter().find(|one| one.worker_id == id);
    match worker_unfit(worker, lead, 1, true) {
        Some(refusal) => Err(refusal.into()),
        None => Ok(worker.map_or(1, |worker| repository_limit(worker, lead))),
    }
}

/// Which worker is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked<'a> {
    AnyFree,
    Named(&'a str),
}

impl<'a> Asked<'a> {
    /// As a call and a plan name it: `auto`, or a worker's id.
    pub fn of(worker: &'a str) -> Self {
        match worker {
            "auto" => Self::AnyFree,
            id => Self::Named(id),
        }
    }
}
