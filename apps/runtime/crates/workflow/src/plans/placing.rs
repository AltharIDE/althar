//! Where a plan not yet begun runs (`placeOn`, `holdIfUnfit`, `problem`, `place` and `moveOut`, packages/runtime/src/workflow/plans/plans.ts;
//! ADR-103): on the workspace, or a worker chosen as it counts down or is held, one that can take it now
//! (`althar_rt_read::placement`). Started here, its first step waiting for room, a worker takes it still.

use althar_domain::{AggregateType, PlanState};
use althar_kit::errors::PlacementRefusedWhy as Why;
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Row as Row_};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_read::Reading;
use althar_rt_read::placement::{Asked, Lead, Refusal, Requirements, place_of};
use althar_rt_read::standing::before_start;
use althar_rt_read::workers::available;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::ProjectWorker;

use super::record::{Plan, says};
use crate::runs::record::{implement_of, is_skipped, steps_of};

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

/// What of a plan says where its task can run.
fn requirements<'a>(
    connection: &Connection,
    plan: &Plan,
    parameters: &Json,
    steps: &'a [Json],
) -> Result<Requirements<'a>, ReadError> {
    let count = "SELECT count(*) FROM task_repository_requirements WHERE task_id = ?1";
    let count: Option<i64> = first(connection, count, [&plan.task], |row| row.get(0))?;
    Ok(Requirements {
        workspace_only: match parameters.get("workspaceOnly") {
            Some(Json::Bool(only)) => *only,
            _ => says(parameters, "here"),
        },
        reads: says(parameters, "reads"),
        is_local: parameters.text_of("worksIn") == Some("checkout"),
        repositories: count.unwrap_or_default(),
        lead: lead_in(steps),
    })
}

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
    let requires = requirements(connection, plan, parameters, &steps)?;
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

/// Changes where a task's run and its accepted plan say it runs, in one write, so nothing is lost between two places (`rewritePlacement`,
/// packages/runtime/src/workspace/workers/taskPlaces.ts).
fn rewrite_placement(
    writing: &Writing<'_>,
    (task_id, actor_id): (&str, &str),
    update: impl Fn(&mut Json),
) -> Result<(), ActError> {
    type Row = (bool, String, String, String);
    let placed: Vec<Row> = writing.read(|connection| {
        let placed = "SELECT 1, id, project_id, parameters FROM runs WHERE task_id = ?1 AND state = 'running'
          UNION ALL
          SELECT 0, id, project_id, parameters FROM task_plans WHERE task_id = ?1 AND state = 'accepted'";
        let row = |row: &Row_<'_>| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?));
        rows(connection, placed, [task_id], row).map_err(ActError::from)
    })?;
    for (is_run, id, project_id, parameters) in placed {
        let mut parameters = Json::parse(&parameters)
            .map_err(|error| ReadError::unreadable("where a task runs", error))?;
        update(&mut parameters);
        let revision = match is_run {
            true => writing.change(&id, &set!("runs"; "parameters" => parameters.text()))?,
            false => writing.change(&id, &set!("task_plans"; "parameters" => parameters.text()))?,
        };
        let (aggregate_type, kind) = match is_run {
            true => (AggregateType::Run, "run.plan_changed"),
            false => (AggregateType::TaskPlan, "task_plan.changed"),
        };
        writing.record(&Fact {
            project_id: Some(&project_id),
            aggregate_type,
            aggregate_id: &id,
            revision,
            kind,
            payload: fields! { "workerId" => parameters.get("workerId").cloned() },
            actor_id,
            command_id: None,
        })?;
    }
    Ok(())
}
