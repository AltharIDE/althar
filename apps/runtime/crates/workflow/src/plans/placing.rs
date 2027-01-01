//! Where a plan not yet begun runs (`placeOn`, `holdIfUnfit`, `problem`, `place` and `moveOut`, packages/runtime/src/workflow/plans/plans.ts;
//! ADR-103): on the workspace, or a worker chosen as it counts down or is held, one that can take it now
//! (`althar_rt_read::placement`). Started here, its first step waiting for room, a worker takes it still.

use althar_domain::PlanState;
use althar_kit::errors::PlacementRefusedWhy as Why;
use althar_record::Writing;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_read::Reading;
use althar_rt_read::placement::{Asked, Lead, Refusal, place_of};
use althar_rt_read::standing::before_start;
use althar_rt_read::workers::available;
use althar_rt_sessions::turns::thread_moves::MovedLead;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::ProjectWorker;

use super::record::Plan;
use crate::runs::record::{implement_of, is_skipped, steps_of};
use crate::runs::task_places::{leads_as, requirements, rewrite_placement};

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

/// Refused as it has begun.
pub(super) fn begun() -> ActError {
    Refusal::of(Why::Started).refused()
}

/// The workers a project has now, as a plan's place is judged by them: read before what places it is written.
pub(super) type There = [ProjectWorker];

/// Who leads a plan of these steps, as its place is judged by it: none where nobody implements it.
pub fn lead_in(steps: &[Json]) -> Option<Lead<'_>> {
    let lead = implement_of(steps).filter(|lead| !is_skipped(lead))?;
    Some(Lead {
        agent_id: lead.text_of("agentId").unwrap_or_default(),
        model: lead.text_of("model"),
    })
}

/// What a plan holds as it starts, where its place changes that: a start that names no place runs where the person chose, one
/// that names one keeps it. Refused where the place can't take it.
pub(super) fn placement(
    writing: &Writing<'_>,
    plan: &Plan,
    parameters: &Json,
    (on, there): (On<'_>, &There),
) -> Result<Option<Json>, ActError> {
    writing.read(|connection| place_on(connection, plan, parameters, (on, there)))
}

fn place_on(
    connection: &Connection,
    plan: &Plan,
    parameters: &Json,
    (on, there): (On<'_>, &There),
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
    let steps = steps_of(parameters);
    let requires = requirements(connection, &plan.task, parameters, lead_in(&steps))?;
    let on = place_of(there, &requires, Asked::of(worker)).map_err(|refusal| refusal.refused())?;
    let mut placed = parameters.clone();
    placed.remove("runsOn");
    placed.set_before("runsOn", worker, &[]);
    placed.set_before("workerId", on.worker_id.as_str(), &[]);
    Ok(Some(placed))
}

/// What keeps a plan not yet begun from starting where it is placed; none where nothing does.
pub(super) fn problem(
    connection: &Connection,
    reading: &Reading,
    plan_id: &str,
) -> Result<Option<ActError>, ReadError> {
    let plan = Plan::load(connection, plan_id)?;
    if plan.state != PlanState::Proposed {
        return Ok(None);
    }
    let there = available(connection, reading, &plan.project)?;
    match place_on(connection, &plan, &plan.parameters, (On::AsPlaced, &there)) {
        Ok(_) => Ok(None),
        Err(ActError::Read(error)) => Err(error),
        Err(problem) => Ok(Some(problem)),
    }
}

/// Holds a plan counting down whose place can no longer take it, as a change to it or the place chosen made it: whether it
/// was held.
pub(super) fn hold_if_unfit(
    writing: &Writing<'_>,
    (plan_id, actor_id): (&str, &str),
    there: &There,
) -> Result<bool, ActError> {
    let plan = Plan::now(writing, plan_id)?;
    if !plan.counts_down() || plan.parameters.get("runsOn").is_none() {
        return Ok(false);
    }
    match placement(writing, &plan, &plan.parameters, (On::AsPlaced, there)) {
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
    /// The model its lead is on there instead, for one that waits here to start: the one checked there, and kept.
    pub model: Option<&'a str>,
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

/// What a place chosen for a plan came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Placed {
    /// The plan has it, held or not, as one counting down is that the place can't take now.
    Kept { held: bool },
    /// Started here, its first step waiting, it waits for its worker instead: which, and where its folders are here.
    Out {
        worker_id: String,
        worktrees: Vec<String>,
    },
}

/// A place as a plan keeps it, in place of any before.
fn keeps_choice(parameters: &mut Json, choice: Choice<'_>) {
    parameters.remove("runsOn");
    parameters.remove("runsOnChosenAt");
    if let Some(runs_on) = choice.runs_on {
        parameters.set_before("runsOn", runs_on, &[]);
    }
    if let Some(chosen_at) = choice.chosen_at {
        parameters.set_before("runsOnChosenAt", chosen_at, &[]);
    }
}

/// The plan's lead on another model, where one is given.
fn leads_on(parameters: &mut Json, model: Option<&str>) {
    let lead = MovedLead {
        model: model.map(str::to_owned),
        effort: None,
    };
    leads_as(parameters, &lead);
}

/// Puts a plan not yet begun where the person chose.
pub(super) fn place(
    writing: &Writing<'_>,
    (actor_id, plan_id): (&str, &str),
    choice: Choice<'_>,
    there: &There,
) -> Result<Placed, ActError> {
    const AS_IT_IS: Placed = Placed::Kept { held: false };
    let plan = Plan::now(writing, plan_id)?;
    let later = choice.is_later(&plan.parameters);
    if plan.state == PlanState::Proposed {
        // One made before the choice it has, reaching it after: the later one stands.
        if !later {
            return Ok(AS_IT_IS);
        }
        let mut parameters = plan.parameters.clone();
        keeps_choice(&mut parameters, choice);
        plan.holds(writing, &parameters, actor_id)?;
        let held = hold_if_unfit(writing, (plan_id, actor_id), there)?;
        return Ok(Placed::Kept { held });
    }
    // Started here, its first step still waiting for room, the worker takes it: checked as a start is, before anything moves, and
    // one it can't take stays where it waits.
    let Some(runs_on) = choice.runs_on else {
        return Err(begun());
    };
    if plan.state != PlanState::Accepted || plan.parameters.get("workerId").is_some() {
        return Err(begun());
    }
    if !later {
        return Ok(AS_IT_IS);
    }
    let waits = writing.read(|connection| {
        let stands = before_start(connection, &plan.task).map_err(ActError::from)?;
        Ok::<_, ActError>(stands.waits)
    })?;
    if !waits {
        return Err(begun());
    }
    let mut placing = plan.parameters.clone();
    keeps_choice(&mut placing, choice);
    leads_on(&mut placing, choice.model);
    let on = (On::Worker(runs_on), there);
    let placed = placement(writing, &plan, &placing, on)?;
    let Some(worker_id) = placed
        .as_ref()
        .and_then(|placed| placed.text_of("workerId"))
    else {
        return Err(begun());
    };
    rewrite_placement(writing, (&plan.task, actor_id), |now| {
        now.set_before("workerId", worker_id, &[]);
        leads_on(now, choice.model);
        now.set_before("runsOn", runs_on, &[]);
        if let Some(chosen_at) = choice.chosen_at {
            now.set_before("runsOnChosenAt", chosen_at, &[]);
        }
    })?;
    touch_card(writing, &plan.task)?;
    let worktrees = writing.read(|connection| {
        let paths = "SELECT path FROM folders WHERE task_id = ?1 AND access = 'write'";
        rows(connection, paths, [&plan.task], |row| row.get(0)).map_err(ActError::from)
    })?;
    Ok(Placed::Out {
        worker_id: worker_id.to_owned(),
        worktrees,
    })
}
