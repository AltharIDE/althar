//! Where a plan can run, and what keeps it from running where it is set to: the rules of the contract's
//! `workers/workerPlacement.ts` that Runs on (`runs_on`) reads. The runtime checks the same rules as it starts a task.
//! A stand-in here until the contract's rules are ported to `althar_contract`; only what Runs on reads is ported.

use althar_contract::{
    PlanStep, PlanStepKey, ProjectWorker, RepositoryAccess, WorkerCapacityPlatform,
    WorkerPlanRequirements, WorkerReadinessModelModel, WorkerReadinessSandbox, WorksIn,
};
use althar_words::{
    args::{ErrorsWorkCantFetchArg1, Unfit},
    words,
};

/// The most repositories a worker takes of one plan, where its lead's agent works in several.
const REPOSITORY_LIMIT: i64 = 8;

/// The lead: the step that implements, unless it is skipped.
fn worker_lead(steps: &[PlanStep]) -> Option<&PlanStep> {
    steps
        .iter()
        .find(|step| step.key == PlanStepKey::Implement && !step.skipped)
}

pub fn worker_repository_limit(worker: Option<&ProjectWorker>, steps: &[PlanStep]) -> i64 {
    let multi = worker_lead(steps).is_some_and(|lead| {
        worker
            .and_then(|worker| worker.multi_repo_providers.as_ref())
            .is_some_and(|providers| providers.contains(&lead.agent_id))
    });
    if multi { REPOSITORY_LIMIT } else { 1 }
}

/// A worker as the window names it: by its system and the end of its id, Linux worker 3f9a2c. Linux where it hasn't said.
pub fn worker_name_of(worker_id: &str, platform: Option<WorkerCapacityPlatform>) -> String {
    let chars: Vec<char> = worker_id.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(6)..].iter().collect();
    let name = &words().errors.work.worker_name;
    match platform {
        Some(WorkerCapacityPlatform::Macos) => name.mac(&tail),
        Some(WorkerCapacityPlatform::Windows) => name.windows(&tail),
        _ => name.linux(&tail),
    }
}

/// A worker as the window names it: as the person added it, where they did; else by its system and the end of its id.
pub fn worker_name(worker: &ProjectWorker) -> String {
    worker.name.clone().unwrap_or_else(|| {
        worker_name_of(
            &worker.worker_id,
            worker.capacity.as_ref().map(|capacity| capacity.platform),
        )
    })
}

/// Why no worker can take a task, whichever worker: what the plan is, not what any worker has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanUnfit {
    /// The workspace's runtime is older than the window's, and says nothing of where a task can run.
    Unknown,
    /// It stays where it was asked, such as a quick task from this computer.
    Workspace,
    /// A review of a pull request: it only reads, on the workspace.
    Review,
    /// It works Local, in the person's own checkout.
    Local,
    Repositories {
        count: i64,
        limit: i64,
    },
    Lead,
}

/// A repository a worker fetches, as words name it: by its path on its code host, and how its git signs in there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryFetch {
    pub repository: String,
    pub host: Option<String>,
    pub problem: String,
    pub sign_in: Option<Vec<String>>,
}

/// Why one worker can't take a task now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerUnfit {
    /// Not connected, or no longer granted this project.
    Gone,
    Busy,
    /// Out of folder disk or memory.
    Full,
    /// It hasn't said what its own check found: an older worker, or one whose check hasn't finished.
    Unchecked,
    /// Its own check found its agents' sandbox can't start there: why, and what lets it where something would.
    Sandbox {
        problem: String,
        fix: Option<String>,
    },
    /// Too little disk left for a task's checkout and its setup.
    Disk {
        free_mib: i64,
    },
    /// It has no git, which a task's checkout needs.
    Git,
    Lead,
    /// It hasn't the lead's agent.
    Agent {
        agent_id: String,
    },
    /// It has the lead's agent, not signed in there.
    SignedOut {
        agent_id: String,
    },
    /// Its check hasn't started the lead's agent once yet, or it couldn't: why, in the agent's own words.
    AgentStarts {
        agent_id: String,
        problem: Option<String>,
    },
    Repositories {
        count: i64,
        limit: i64,
    },
    /// Its check found it can't fetch one of the project's repositories from its code host with its own sign-in: which,
    /// from where, what git said there, and the commands that sign its git in, where the host has them.
    Fetch(RepositoryFetch),
}

impl WorkerUnfit {
    /// As far as a worker's row says it (`app.projects.runsOn.unfit`).
    pub fn as_unfit(&self) -> Unfit<'_> {
        let kind = |kind| Unfit {
            kind,
            ..Unfit::default()
        };
        match self {
            WorkerUnfit::Gone => kind("gone"),
            WorkerUnfit::Busy => kind("busy"),
            WorkerUnfit::Full => kind("full"),
            WorkerUnfit::Unchecked => kind("unchecked"),
            WorkerUnfit::Sandbox { problem, .. } => Unfit {
                problem: Some(problem),
                ..kind("sandbox")
            },
            WorkerUnfit::Disk { free_mib } => Unfit {
                free_mib: Some(*free_mib as f64),
                ..kind("disk")
            },
            WorkerUnfit::Git => kind("git"),
            WorkerUnfit::Lead => kind("lead"),
            WorkerUnfit::Agent { agent_id } => Unfit {
                agent_id: Some(agent_id),
                ..kind("agent")
            },
            WorkerUnfit::SignedOut { agent_id } => Unfit {
                agent_id: Some(agent_id),
                ..kind("signedOut")
            },
            WorkerUnfit::AgentStarts { agent_id, problem } => Unfit {
                agent_id: Some(agent_id),
                problem: problem.as_deref(),
                ..kind("agentStarts")
            },
            WorkerUnfit::Repositories { count, limit } => Unfit {
                count: Some(*count as f64),
                limit: Some(*limit as f64),
                ..kind("repositories")
            },
            WorkerUnfit::Fetch(fetch) => Unfit {
                repository: Some(&fetch.repository),
                ..kind("fetch")
            },
        }
    }
}

/// What git said, without the stops and spaces it ends in.
fn without_trailing_stops(said: &str) -> &str {
    said.trim_end_matches(|c: char| c == '.' || c.is_whitespace() || c == '\u{feff}')
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

/// Why a worker can't fetch a repository from its code host, in sentences: what git said there, and how to sign it in.
pub fn cant_fetch_words(name: &str, fetch: &RepositoryFetch) -> String {
    let sign_in: Option<Vec<&str>> = fetch
        .sign_in
        .as_ref()
        .map(|commands| commands.iter().map(String::as_str).collect());
    words().errors.work.cant_fetch(
        name,
        &ErrorsWorkCantFetchArg1 {
            repository: &fetch.repository,
            host: fetch.host.as_deref(),
            said: without_trailing_stops(&fetch.problem),
            sign_in: sign_in.as_deref(),
        },
    )
}

/// The first of a worker's project's repositories its check found it can't fetch, where there is one.
pub fn fetch_unfit(worker: &ProjectWorker) -> Option<WorkerUnfit> {
    let refused: &RepositoryAccess = worker
        .access
        .as_ref()?
        .iter()
        .find(|access| !access.fetches)?;
    Some(WorkerUnfit::Fetch(RepositoryFetch {
        repository: refused.repository.clone(),
        host: refused.host.clone(),
        problem: refused.problem.clone().unwrap_or_default(),
        sign_in: refused.sign_in.clone(),
    }))
}

/// Less free disk than this, and a task's checkout and setup may not fit.
pub const WORKER_DISK_MIB: i64 = 2_048;

/// None where a task's repositories fit: no repositories, or more than the limit, don't.
fn repositories_unfit(count: i64, limit: i64) -> Option<(i64, i64)> {
    (count == 0 || count > limit).then_some((count, limit))
}

pub fn worker_plan_unfit(
    requirements: Option<&WorkerPlanRequirements>,
    folder: Option<WorksIn>,
    steps: &[PlanStep],
) -> Option<PlanUnfit> {
    let Some(requirements) = requirements else {
        return Some(PlanUnfit::Unknown);
    };
    if requirements.workspace_only {
        return Some(PlanUnfit::Workspace);
    }
    if requirements.read_only {
        return Some(PlanUnfit::Review);
    }
    if folder == Some(WorksIn::Checkout) {
        return Some(PlanUnfit::Local);
    }
    repositories_unfit(requirements.repository_count, REPOSITORY_LIMIT)
        .map(|(count, limit)| PlanUnfit::Repositories { count, limit })
        .or_else(|| worker_lead(steps).is_none().then_some(PlanUnfit::Lead))
}

/// Why this worker can't take the task, or none where it can. `chosen`, the person picked it by name: one with no room now
/// (as many at work there as its own number, or an older release's one task) takes it anyway, the task waiting in Up next
/// for it; only a pick of any free worker passes over it.
pub fn worker_unfit(
    worker: Option<&ProjectWorker>,
    steps: &[PlanStep],
    repositories: i64,
    chosen: bool,
) -> Option<WorkerUnfit> {
    let Some(worker) = worker.filter(|worker| worker.offline.is_none()) else {
        return Some(WorkerUnfit::Gone);
    };
    if worker.busy && !chosen {
        return Some(WorkerUnfit::Busy);
    }
    if worker
        .capacity
        .as_ref()
        .is_some_and(|capacity| capacity.free_disk_mib == 0 || capacity.free_memory_mib == 0)
    {
        return Some(WorkerUnfit::Full);
    }
    // What its own check found: work goes only where it found the sandbox starts, which every agent there runs in.
    let Some(readiness) = &worker.readiness else {
        return Some(WorkerUnfit::Unchecked);
    };
    if let WorkerReadinessSandbox::Problem(sandbox) = &readiness.sandbox {
        return Some(WorkerUnfit::Sandbox {
            problem: sandbox.problem.clone(),
            fix: sandbox.fix.clone(),
        });
    }
    if let Some(capacity) = &worker.capacity
        && capacity.free_disk_mib < WORKER_DISK_MIB
    {
        return Some(WorkerUnfit::Disk {
            free_mib: capacity.free_disk_mib,
        });
    }
    if !readiness.tools.iter().any(|tool| tool.name == "git") {
        return Some(WorkerUnfit::Git);
    }
    if let Some(fetches) = fetch_unfit(worker) {
        return Some(fetches);
    }
    let Some(lead) = worker_lead(steps) else {
        return Some(WorkerUnfit::Lead);
    };
    worker_agent_unfit(Some(worker), &lead.agent_id).or_else(|| {
        repositories_unfit(repositories, worker_repository_limit(Some(worker), steps))
            .map(|(count, limit)| WorkerUnfit::Repositories { count, limit })
    })
}

/// Whether the worker has checked this agent and can start it now.
pub fn worker_agent_unfit(worker: Option<&ProjectWorker>, agent_id: &str) -> Option<WorkerUnfit> {
    let Some(worker) = worker.filter(|worker| worker.offline.is_none()) else {
        return Some(WorkerUnfit::Gone);
    };
    let Some(readiness) = &worker.readiness else {
        return Some(WorkerUnfit::Unchecked);
    };
    if let WorkerReadinessSandbox::Problem(sandbox) = &readiness.sandbox {
        return Some(WorkerUnfit::Sandbox {
            problem: sandbox.problem.clone(),
            fix: sandbox.fix.clone(),
        });
    }
    if !worker.providers.iter().any(|provider| provider == agent_id) {
        return Some(WorkerUnfit::Agent {
            agent_id: agent_id.to_owned(),
        });
    }
    if worker
        .signed_in
        .as_ref()
        .is_some_and(|signed_in| !signed_in.iter().any(|agent| agent == agent_id))
    {
        return Some(WorkerUnfit::SignedOut {
            agent_id: agent_id.to_owned(),
        });
    }
    let started = readiness
        .agents
        .as_ref()
        .and_then(|agents| agents.iter().find(|agent| agent.provider_id == agent_id));
    if started.is_none_or(|agent| !agent.starts) {
        return Some(WorkerUnfit::AgentStarts {
            agent_id: agent_id.to_owned(),
            problem: started.and_then(|agent| agent.problem.clone()),
        });
    }
    None
}

/// The models a worker's agent offers there, as its check found them; none where it hasn't said.
pub fn worker_models<'a>(
    worker: Option<&'a ProjectWorker>,
    agent_id: &str,
) -> Option<&'a [WorkerReadinessModelModel]> {
    let models = &worker?
        .readiness
        .as_ref()?
        .models
        .iter()
        .find(|entry| entry.provider_id == agent_id)?
        .models;
    (!models.is_empty()).then_some(models.as_slice())
}

/// Whether a model is one a worker's agent offers there, by its id, or by its id and name as a plan may keep it
/// (`gpt-6.2-sol GPT-6.2 Sol`). A worker that hasn't said takes any.
pub fn worker_offers_model(
    worker: Option<&ProjectWorker>,
    agent_id: &str,
    model: Option<&str>,
) -> bool {
    let (Some(model), Some(models)) = (model, worker_models(worker, agent_id)) else {
        return true;
    };
    models
        .iter()
        .any(|one| model == one.id || model.starts_with(&format!("{} ", one.id)))
}

/// The lead's model where the worker's agent doesn't offer it there: the person picks one it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelUnfit {
    pub agent_id: String,
    pub model: String,
}

pub fn worker_model_unfit(
    worker: Option<&ProjectWorker>,
    steps: &[PlanStep],
) -> Option<ModelUnfit> {
    let lead = worker_lead(steps)?;
    worker?;
    let model = lead.model.as_deref();
    if worker_offers_model(worker, &lead.agent_id, model) {
        None
    } else {
        Some(ModelUnfit {
            agent_id: lead.agent_id.clone(),
            model: model.unwrap_or_default().to_owned(),
        })
    }
}

/// Where a worker's agent doesn't offer the lead's model there, in a sentence, by the worker's name and the model's.
pub fn worker_model_words(name: &str, model: &str) -> String {
    words().errors.work.worker_model(name, model)
}

/// Why no worker can take it, in a sentence: an answer the runtime gives, and the line the window shows.
pub fn plan_unfit_words(unfit: &PlanUnfit, workspace: &str) -> String {
    let said = &words().errors.work.plan_unfit;
    match unfit {
        PlanUnfit::Unknown => said.unknown.to_owned(),
        PlanUnfit::Workspace => said.workspace(workspace),
        PlanUnfit::Review => said.review(workspace),
        PlanUnfit::Local => said.local.to_owned(),
        PlanUnfit::Repositories { count, limit } => {
            words()
                .errors
                .work
                .repositories(None, *count as f64, *limit as f64)
        }
        PlanUnfit::Lead => said.lead.to_owned(),
    }
}

/// Why this worker can't take it, in a sentence, by its name.
pub fn worker_unfit_words(unfit: &WorkerUnfit, name: &str) -> String {
    let said = &words().errors.work.worker_unfit;
    match unfit {
        WorkerUnfit::Gone => said.gone(name),
        WorkerUnfit::Busy => said.busy(name),
        WorkerUnfit::Full => said.full(name),
        WorkerUnfit::Lead => said.lead.to_owned(),
        WorkerUnfit::Agent { .. } => said.agent(name),
        WorkerUnfit::SignedOut { .. } => said.signed_out(name),
        WorkerUnfit::Unchecked => said.unchecked(name),
        WorkerUnfit::AgentStarts { problem, .. } => said.agent_starts(name, problem.as_deref()),
        WorkerUnfit::Sandbox { problem, .. } => said.sandbox(name, problem),
        WorkerUnfit::Disk { free_mib } => said.disk(name, *free_mib as f64 / 1024.0),
        WorkerUnfit::Git => said.git(name),
        WorkerUnfit::Repositories { count, limit } => {
            words()
                .errors
                .work
                .repositories(Some(name), *count as f64, *limit as f64)
        }
        WorkerUnfit::Fetch(fetch) => cant_fetch_words(name, fetch),
    }
}

/// Prefer a current resource report, then spare memory, disk and CPU. A stable ID breaks ties.
pub fn automatic_worker<'a>(
    workers: &'a [ProjectWorker],
    steps: &[PlanStep],
    repositories: i64,
) -> Option<&'a ProjectWorker> {
    let mut fit: Vec<&ProjectWorker> = workers
        .iter()
        .filter(|worker| worker_unfit(Some(worker), steps, repositories, false).is_none())
        .collect();
    fit.sort_by(|left, right| {
        let (a, b) = (left.capacity.as_ref(), right.capacity.as_ref());
        let of = |capacity: Option<&althar_contract::WorkerCapacity>,
                  take: fn(&althar_contract::WorkerCapacity) -> i64| {
            capacity.map_or(-1, take)
        };
        of(b, |c| c.free_memory_mib)
            .cmp(&of(a, |c| c.free_memory_mib))
            .then_with(|| of(b, |c| c.free_disk_mib).cmp(&of(a, |c| c.free_disk_mib)))
            .then_with(|| of(b, |c| c.cpu_cores).cmp(&of(a, |c| c.cpu_cores)))
            .then_with(|| left.worker_id.cmp(&right.worker_id))
    });
    fit.into_iter().next()
}

/// Said under Run on, where the person asked for any free worker and none is.
pub fn automatic_worker_unavailable() -> &'static str {
    words().errors.work.no_worker_free
}
