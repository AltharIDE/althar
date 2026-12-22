//! Where a plan runs (ADR-103), as its card offers it while it counts down or is held: the workspace, any free
//! worker, or one of the workspace's workers, each with where it stands; and what keeps it from starting where it is set
//! to run. The runtime checks the same rules (the contract's workerPlacement) as it starts it.

use althar_contract::{PlanStep, ProjectWorker, WorkerPlanRequirements, WorksIn};
use althar_words::{
    args::{
        AppProjectsRunsOnFreeWorker, AppProjectsRunsOnFreeWorkerCapacity,
        AppProjectsRunsOnQueuesWorker, Load,
    },
    types::AppProjectsRunsOn,
    words,
};

use super::worker_placement::{
    PlanUnfit, automatic_worker, automatic_worker_unavailable, plan_unfit_words,
    worker_model_unfit, worker_model_words, worker_name, worker_name_of, worker_plan_unfit,
    worker_unfit, worker_unfit_words,
};

/// Whichever worker is free, picked as it starts; the workspace is its own value.
pub const HOME: &str = "workspace";
pub const ANY: &str = "auto";

pub fn runs_on_text() -> &'static AppProjectsRunsOn {
    &words().app.projects.runs_on
}

/// What a place is, as the picker draws it.
// kit: coordinator/LaunchPlace once ported
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Workspace,
    Any,
    Worker,
}

/// A place a plan can be launched on, as the picker offers it.
// kit: coordinator/LaunchPlace once ported
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPlace {
    pub value: String,
    pub label: String,
    pub kind: PlaceKind,
    pub disabled: bool,
    pub hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    /// There is something to choose: the workspace has workers, and the task may run on one.
    pub shown: bool,
    pub places: Vec<LaunchPlace>,
    pub note: String,
    /// What keeps it from starting where it is set to run, in a sentence.
    pub problem: Option<String>,
}

/// A model by the name people know it by, from its agent's id and its own.
pub type ModelName<'a> = dyn Fn(&str, &str) -> String + 'a;

/// What `placement_of` reads.
#[derive(Clone)]
pub struct PlacementInput<'a> {
    /// As last read; none before this computer has read them once.
    pub workers: Option<Vec<ProjectWorker>>,
    /// As the workspace said them since this view showed; else the list kept from before, which offers none to pick.
    pub confirmed: bool,
    /// The latest read of them failed.
    pub failed: bool,
    /// `HOME`, `ANY`, or a worker's id.
    pub selected: String,
    pub steps: Vec<PlanStep>,
    pub requirements: Option<WorkerPlanRequirements>,
    pub works_in: Option<WorksIn>,
    /// The workspace, as the window names it: This Mac, or the workspace's own name; none until the window knows which.
    pub workspace: Option<String>,
    pub agent_name: &'a dyn Fn(&str) -> String,
    /// A model by the name people know it by: claude-opus-5-5 Claude Opus 5.5. None names it as it is.
    pub model_name: Option<&'a ModelName<'a>>,
}

fn free_of(worker: &ProjectWorker) -> AppProjectsRunsOnFreeWorker {
    AppProjectsRunsOnFreeWorker {
        capacity: worker
            .capacity
            .as_ref()
            .map(|capacity| AppProjectsRunsOnFreeWorkerCapacity {
                free_memory_mib: capacity.free_memory_mib as f64,
            }),
        load: load_of(worker),
    }
}

/// How a worker with room stands.
pub fn free_words(worker: &ProjectWorker) -> String {
    runs_on_text().free(&free_of(worker))
}

fn load_of(worker: &ProjectWorker) -> Option<Load> {
    worker.load.as_ref().map(|load| Load {
        running: load.running as f64,
        at_once: load.at_once as f64,
    })
}

pub fn placement_of(input: PlacementInput<'_>) -> Placement {
    let PlacementInput {
        workers: listed,
        confirmed,
        failed,
        selected,
        steps,
        requirements,
        works_in,
        workspace,
        agent_name,
        model_name,
    } = input;
    let text = runs_on_text();
    let label = workspace
        .clone()
        .unwrap_or_else(|| text.workspace.to_owned());
    let workers: &[ProjectWorker] = listed.as_deref().unwrap_or(&[]);
    // Not known yet, or not confirmed: listed as they were, none taken until the workspace says how they stand.
    let unsure = listed.is_none() || !confirmed;
    let unsure_hint = if failed {
        text.unconfirmed
    } else {
        text.checking
    };
    let said = workspace
        .clone()
        .unwrap_or_else(|| text.workspace_said.to_owned());
    let repositories = requirements.as_ref().map(|each| each.repository_count);
    let best = automatic_worker(workers, &steps, repositories.unwrap_or(1));
    let chosen = workers.iter().find(|worker| worker.worker_id == selected);
    let plan = worker_plan_unfit(requirements.as_ref(), works_in, &steps);
    let problem = (|| {
        if selected == HOME {
            return None;
        }
        // The worker chosen isn't known yet: the workspace checks it again as it starts.
        if listed.is_none() && plan.is_none() {
            return None;
        }
        if let Some(plan) = &plan {
            return Some(plan_unfit_words(plan, &said));
        }
        if selected == ANY {
            return best
                .is_none()
                .then(|| automatic_worker_unavailable().to_owned());
        }
        if let Some(unfit) = worker_unfit(chosen, &steps, repositories.unwrap_or(1), true) {
            return Some(worker_unfit_words(
                &unfit,
                &match chosen {
                    None => worker_name_of(&selected, None),
                    Some(chosen) => worker_name(chosen),
                },
            ));
        }
        // Its agent there doesn't offer the lead's model: the picker offers what it does.
        let model = worker_model_unfit(chosen, &steps)?;
        let chosen = chosen?;
        let known = match model_name {
            Some(model_name) => model_name(&model.agent_id, &model.model),
            None => model.model.clone(),
        };
        Some(worker_model_words(&worker_name(chosen), &known))
    })();
    // A task no worker can ever take (one that stays on the workspace, a review, or a workspace too old to say) has nothing to choose.
    let never = matches!(
        plan,
        Some(PlanUnfit::Unknown | PlanUnfit::Workspace | PlanUnfit::Review)
    );
    // Not read yet, it may have workers: the picker shows with the card rather than appearing later.
    let shown = selected != HOME || ((listed.is_none() || !workers.is_empty()) && !never);
    let reports = selected == ANY || workers.iter().any(|worker| worker.capacity.is_some());
    let mut places = vec![LaunchPlace {
        value: HOME.to_owned(),
        label,
        kind: PlaceKind::Workspace,
        disabled: false,
        hint: None,
    }];
    if reports {
        let (disabled, hint) = if plan.is_some() {
            (true, None)
        } else if unsure {
            (true, Some(unsure_hint.to_owned()))
        } else if best.is_none() {
            (true, Some(text.none_free.to_owned()))
        } else {
            (false, None)
        };
        places.push(LaunchPlace {
            value: ANY.to_owned(),
            label: text.any.to_owned(),
            kind: PlaceKind::Any,
            disabled,
            hint,
        });
    }
    for worker in workers {
        // Picked by name, one with no room now takes it too, which waits for it.
        let unfit = if plan.is_none() {
            worker_unfit(Some(worker), &steps, repositories.unwrap_or(1), true)
        } else {
            None
        };
        let hint: Option<String> = match &unfit {
            None if worker.busy => Some(text.queues(&AppProjectsRunsOnQueuesWorker {
                load: load_of(worker),
            })),
            None => Some(text.free(&free_of(worker))),
            Some(unfit) => text.unfit(&unfit.as_unfit(), agent_name),
        };
        // Where the plan itself keeps every worker out, the note says why once, and no row says how it stands.
        let (disabled, hint) = if plan.is_some() {
            (true, None)
        } else if unfit.is_none() && unsure {
            (true, Some(unsure_hint.to_owned()))
        } else if unfit.is_none() {
            (false, hint)
        } else {
            (true, hint)
        };
        places.push(LaunchPlace {
            value: worker.worker_id.clone(),
            label: worker_name(worker),
            kind: PlaceKind::Worker,
            disabled,
            hint,
        });
    }
    // A worker chosen that has gone since: still named, so the button and its problem say which.
    if selected != HOME && selected != ANY && chosen.is_none() {
        places.push(LaunchPlace {
            value: selected.clone(),
            label: worker_name_of(&selected, None),
            kind: PlaceKind::Worker,
            disabled: true,
            hint: Some(
                if listed.is_none() {
                    unsure_hint
                } else {
                    text.gone
                }
                .to_owned(),
            ),
        });
    }
    let note = match &plan {
        Some(plan) => plan_unfit_words(plan, &said),
        None if listed.is_none() => if failed { text.unread } else { text.reading }.to_owned(),
        None => text.note(&said),
    };
    Placement {
        shown,
        places,
        note,
        problem,
    }
}
