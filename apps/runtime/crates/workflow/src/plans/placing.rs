//! Where a plan not yet begun runs (`placeOn`, `holdIfUnfit`, `problem`, `place` and `moveOut`, packages/runtime/src/workflow/plans/plans.ts;
//! ADR-103): on the workspace, or a worker chosen as it counts down or is held. No worker is enrolled here yet (R5), so a place
//! on one is refused as the TypeScript refuses it where none is.

use althar_domain::PlanState;
use althar_kit::errors::{ErrorCode, PlacementRefusedWhy as Why};
use althar_record::Writing;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_read::standing::before_start;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::record::{Plan, says};
use crate::runs::record::{implement_of, is_skipped, steps_of};

/// A pick of any worker with room.
const ANY: &str = "auto";

/// How many repositories a task on a worker may change.
const REPOSITORIES: i64 = 8;

/// Where a start says a plan runs.
#[derive(Clone, Copy, Debug)]
pub enum On<'a> {
    /// Where the person chose as it counted down or was held.
    AsPlaced,
    Workspace,
    Worker(&'a str),
}

impl<'a> On<'a> {
    /// As a call says it: left out, null for the workspace, or a worker's id.
    pub fn said(worker: Option<Option<&'a str>>) -> Self {
        match worker {
            None => Self::AsPlaced,
            Some(None) => Self::Workspace,
            Some(Some(worker)) => Self::Worker(worker),
        }
    }
}

/// Refused where a task runs, by its code, as a call refuses what it isn't given.
fn refused(why: Why, name: Option<&str>, count: Option<(i64, i64)>) -> ActError {
    ActError::Called {
        reason: "Invalid",
        code: Box::new(ErrorCode::PlacementRefused {
            why,
            name: name.map(str::to_owned),
            count: count.map(|(count, _)| count),
            most: count.map(|(_, most)| most),
            free_mib: None,
            model: None,
            problem: None,
            workspace: None,
            repository: None,
            host: None,
            sign_in: None,
        }),
    }
}

/// Refused as it has begun.
pub(super) fn begun() -> ActError {
    refused(Why::Started, None, None)
}

/// Refused on a worker, with none here: any was to be picked, or one that isn't there was named.
fn no_worker(worker: &str) -> ActError {
    match worker {
        ANY => refused(Why::NoneFree, None, None),
        _ => refused(Why::Gone, Some("That worker"), None),
    }
}

/// Refused for a task on its way to a worker as it is started: an aside runs on the workspace.
pub fn unplaced(worker: &str, aside: bool) -> ActError {
    if aside {
        refused(Why::Aside, None, None)
    } else {
        no_worker(worker)
    }
}

/// Why no worker can take the task as its plan has it.
fn unfit(
    connection: &Connection,
    plan: &Plan,
    parameters: &Json,
) -> Result<Option<ActError>, ReadError> {
    let workspace_only = match parameters.get("workspaceOnly") {
        Some(Json::Bool(only)) => *only,
        _ => says(parameters, "here"),
    };
    if workspace_only {
        return Ok(Some(refused(Why::Workspace, None, None)));
    }
    if says(parameters, "reads") {
        return Ok(Some(refused(Why::Review, None, None)));
    }
    if parameters.text_of("worksIn") == Some("checkout") {
        return Ok(Some(refused(Why::Local, None, None)));
    }
    let count = "SELECT count(*) FROM task_repository_requirements WHERE task_id = ?1";
    let count: i64 = first(connection, count, [&plan.task], |row| row.get(0))?.unwrap_or_default();
    if count == 0 || count > REPOSITORIES {
        return Ok(Some(refused(
            Why::Repositories,
            None,
            Some((count, REPOSITORIES)),
        )));
    }
    let steps = steps_of(parameters);
    let leads = implement_of(&steps).is_some_and(|lead| !is_skipped(lead));
    Ok((!leads).then(|| refused(Why::Lead, None, None)))
}

/// What a plan holds as it starts, where its place changes that: a start that names no place runs where the person chose, one
/// that names one keeps it. Refused where the place can't take it.
pub(super) fn placement(
    writing: &Writing<'_>,
    plan: &Plan,
    parameters: &Json,
    on: On<'_>,
) -> Result<Option<Json>, ActError> {
    writing.read(|connection| place_on(connection, plan, parameters, on))
}

fn place_on(
    connection: &Connection,
    plan: &Plan,
    parameters: &Json,
    on: On<'_>,
) -> Result<Option<Json>, ActError> {
    let chosen = parameters.text_of("runsOn");
    let worker = match on {
        On::Workspace => None,
        On::AsPlaced => chosen,
        On::Worker(worker) => Some(worker),
    };
    let Some(worker) = worker else {
        // A plan brought back to Hold may still hold its previous acceptance's placement.
        if chosen.is_none() && parameters.get("workerId").is_none() {
            return Ok(None);
        }
        let mut here = parameters.clone();
        here.remove("runsOn");
        here.remove("workerId");
        return Ok(Some(here));
    };
    let unfit = unfit(connection, plan, parameters)?;
    Err(unfit.unwrap_or_else(|| no_worker(worker)))
}

/// What keeps a plan not yet begun from starting where it is placed; none where nothing does.
pub(super) fn problem(
    connection: &Connection,
    plan_id: &str,
) -> Result<Option<ActError>, ReadError> {
    let plan = Plan::load(connection, plan_id)?;
    if plan.state != PlanState::Proposed {
        return Ok(None);
    }
    match place_on(connection, &plan, &plan.parameters, On::AsPlaced) {
        Ok(_) => Ok(None),
        Err(ActError::Read(error)) => Err(error),
        Err(problem) => Ok(Some(problem)),
    }
}

/// Holds a plan counting down whose place can no longer take it, as a change to it or the place chosen made it: whether it
/// was held.
pub(super) fn hold_if_unfit(
    writing: &Writing<'_>,
    plan_id: &str,
    actor_id: &str,
) -> Result<bool, ActError> {
    let plan = Plan::now(writing, plan_id)?;
    if !plan.counts_down() || plan.parameters.get("runsOn").is_none() {
        return Ok(false);
    }
    match placement(writing, &plan, &plan.parameters, On::AsPlaced) {
        Ok(_) => Ok(false),
        Err(ActError::Called { .. }) => {
            plan.held(writing, actor_id)?;
            Ok(true)
        }
        Err(error) => Err(error),
    }
}

/// A place the person chose for a plan.
#[derive(Clone, Copy, Debug)]
pub struct Choice<'a> {
    /// A worker, or none for the workspace.
    pub runs_on: Option<&'a str>,
    /// When their window says they chose it, so choices that reach it out of order leave the latest.
    pub chosen_at: Option<f64>,
}

impl Choice<'_> {
    /// Whether it was made after the one a plan has.
    fn is_later(&self, parameters: &Json) -> bool {
        match (self.chosen_at, parameters.get("runsOnChosenAt")) {
            (Some(chosen), Some(Json::Number(before))) => chosen > *before,
            _ => true,
        }
    }
}

/// Puts a plan not yet begun where the person chose: whether it was held, as one counting down is that the place can't take now.
pub(super) fn place(
    writing: &Writing<'_>,
    actor_id: &str,
    plan_id: &str,
    choice: Choice<'_>,
) -> Result<bool, ActError> {
    let plan = Plan::now(writing, plan_id)?;
    let later = choice.is_later(&plan.parameters);
    if plan.state == PlanState::Proposed {
        // One made before the choice it has, reaching it after: the later one stands.
        if !later {
            return Ok(false);
        }
        let mut parameters = plan.parameters.clone();
        parameters.remove("runsOn");
        parameters.remove("runsOnChosenAt");
        if let Some(runs_on) = choice.runs_on {
            parameters.set_before("runsOn", runs_on, &[]);
        }
        if let Some(chosen_at) = choice.chosen_at {
            parameters.set_before("runsOnChosenAt", chosen_at, &[]);
        }
        plan.holds(writing, &parameters, actor_id)?;
        return hold_if_unfit(writing, plan_id, actor_id);
    }
    // Started here, its first step still waiting for room, a worker would take it: checked as a start is, and it stays where it
    // waits, as none can.
    let Some(runs_on) = choice.runs_on else {
        return Err(begun());
    };
    if plan.state != PlanState::Accepted || plan.parameters.get("workerId").is_some() {
        return Err(begun());
    }
    if !later {
        return Ok(false);
    }
    let holdable = writing.read(|connection| {
        let stands = before_start(connection, &plan.task).map_err(ActError::from)?;
        Ok::<_, ActError>(stands.holdable)
    })?;
    if !holdable {
        return Err(begun());
    }
    placement(writing, &plan, &plan.parameters, On::Worker(runs_on))?;
    Err(begun())
}
