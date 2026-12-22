//! Where a task runs, among the workspace and its workers (ADR-103), and moving it: for a task under way in a worktree of
//! its own, picking another place moves it there once its lead's turn ends, with its work. Where its lead's model isn't
//! offered there, the person picks one that is.

use althar_contract::{
    AgentModels, PlanStep, PlanStepKey, ProjectWorker, TaskPhase, ThreadSnapshotTask,
};

use super::model::WORKSPACE;
use crate::features::project::runs_on::{free_words, runs_on_text};
use crate::features::project::worker_placement::{
    worker_models, worker_name, worker_offers_model, worker_unfit,
};
use crate::shared::models::Choice;

/// A place the task can run, as its menu offers it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spot {
    pub value: String,
    pub label: String,
    pub hint: Option<String>,
    pub disabled: bool,
}

/// Where it runs, or is going, and where else it can.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spots {
    pub value: String,
    pub places: Vec<Spot>,
}

/// The project's workers, as last read.
pub struct Listed<'a> {
    pub workers: &'a [ProjectWorker],
    /// As the workspace said them since this view showed; else the list kept from before, which offers none to pick.
    pub confirmed: bool,
    /// The latest read of them failed.
    pub failed: bool,
}

/// Where a task under way can run: none where there is no worker, or it can't be moved.
pub fn spots_of(
    task: &ThreadSnapshotTask,
    lead: Option<&Choice>,
    listed: &Listed<'_>,
    workspace: &str,
    agent_name: &dyn Fn(&str) -> String,
) -> Option<Spots> {
    let lead = lead?;
    let movable = !listed.workers.is_empty()
        && task.phase != Some(TaskPhase::Settled)
        && task.review.is_none()
        && task.worktree.is_some()
        && task.local != Some(true)
        && task.plan_id.is_none();
    if !movable {
        return None;
    }
    let text = runs_on_text();
    let on = task.worker_id.as_deref().unwrap_or(WORKSPACE);
    let steps = [PlanStep {
        agent_id: lead.agent_id.clone(),
        effort: None,
        key: PlanStepKey::Implement,
        model: lead.model.clone(),
        skipped: false,
        extra: Default::default(),
    }];
    let workers = listed.workers.iter().map(|worker| {
        // The worker it runs on is at work on it: that's where it is, not a reason it can't be.
        let current = worker.worker_id == on;
        let unfit = (!current)
            .then(|| worker_unfit(Some(worker), &steps, 1, false))
            .flatten();
        // As last read, not yet confirmed by the workspace since this view showed: none to move to until it is.
        let unsure = !current && unfit.is_none() && !listed.confirmed;
        let hint = match &unfit {
            _ if unsure && listed.failed => Some(text.unconfirmed.to_owned()),
            _ if unsure => Some(text.checking.to_owned()),
            None => Some(free_words(worker)),
            Some(unfit) => text.unfit(&unfit.as_unfit(), agent_name),
        };
        Spot {
            value: worker.worker_id.clone(),
            label: worker_name(worker),
            hint: hint.filter(|hint| !hint.is_empty()),
            disabled: unfit.is_some() || unsure,
        }
    });
    Some(Spots {
        value: task
            .placing
            .as_ref()
            .map_or_else(|| on.to_owned(), |placing| placing.to.clone()),
        places: std::iter::once(Spot {
            value: WORKSPACE.to_owned(),
            label: workspace.to_owned(),
            ..Spot::default()
        })
        .chain(workers)
        .collect(),
    })
}

/// A move asked first: its lead's model isn't offered there, so the person picks the one it leads on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asking {
    /// Where it goes: [`WORKSPACE`], or a worker's id; and its name.
    pub place: String,
    pub name: String,
    /// The lead's model, by name.
    pub model: String,
    pub pick: Choice,
}

/// Whether the lead's model is offered in a place, by the workspace's own agents or as a worker's check found.
pub fn offered(
    place: &str,
    lead: &Choice,
    models: Option<&[AgentModels]>,
    workers: &[ProjectWorker],
) -> bool {
    let Some(model) = lead.model.as_deref() else {
        return true;
    };
    if place == WORKSPACE {
        return models
            .unwrap_or_default()
            .iter()
            .find(|agent| agent.agent_id == lead.agent_id)
            .is_none_or(|agent| agent.models.iter().any(|one| one.id == model));
    }
    let worker = workers.iter().find(|one| one.worker_id == place);
    worker_offers_model(worker, &lead.agent_id, Some(model))
}

/// What the pick starts from: the first model the lead's agent offers there, where it said.
pub fn first_there(place: &str, agent_id: &str, workers: &[ProjectWorker]) -> Choice {
    let worker = workers.iter().find(|one| one.worker_id == place);
    Choice {
        agent_id: agent_id.to_owned(),
        model: worker_models(worker, agent_id)
            .and_then(|models| models.first())
            .map(|model| model.id.clone()),
        effort: None,
    }
}
