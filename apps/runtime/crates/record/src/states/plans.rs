//! A plan's state (`planStates.ts`; docs/architecture/05, "Task and run lifecycle"), each move with the fact that says it.

use althar_domain::{AggregateType, PLAN_LIFECYCLE, PlanState};

use super::MoveFrom;
use crate::json::Json;
use crate::ledger::{Fact, Set, WriteError, Writing};

/// What the record says of a plan's move: its kind, and who made it.
#[derive(Clone, Copy, Debug)]
pub struct PlanFact<'a> {
    /// The plan's project.
    pub project_id: &'a str,
    /// What happened, as `task_plan.held`.
    pub kind: &'static str,
    /// Who made it.
    pub actor_id: &'a str,
    /// The command it was made by.
    pub command_id: Option<&'a str>,
}

fn said(
    writing: &Writing<'_>,
    plan_id: &str,
    fact: PlanFact<'_>,
    revision: i64,
    payload: Json,
) -> Result<(), WriteError> {
    writing.record(&Fact {
        project_id: Some(fact.project_id),
        aggregate_type: AggregateType::TaskPlan,
        aggregate_id: plan_id,
        revision,
        kind: fact.kind,
        payload,
        actor_id: fact.actor_id,
        command_id: fact.command_id,
    })
}

/// A plan, proposed, as every plan starts, with what else `columns` holds, its id among them, and its fact.
pub fn propose_plan(
    writing: &Writing<'_>,
    plan_id: &str,
    columns: Set,
    fact: PlanFact<'_>,
    payload: Json,
) -> Result<(), WriteError> {
    let columns = Set::of("task_plans")
        .with("id", plan_id.to_owned())
        .and(columns);
    writing.make(
        &PLAN_LIFECYCLE,
        "task_plans",
        PlanState::Proposed,
        columns,
        "Plans.propose",
    )?;
    said(writing, plan_id, fact, 1, payload)
}

/// Moves a plan only from where its caller read it stands, and records `fact` with its new revision: that revision, or
/// none where it stands elsewhere or isn't there, which records nothing.
pub fn move_plan_from(
    writing: &Writing<'_>,
    plan_id: &str,
    MoveFrom { from, edge }: MoveFrom<'_, PlanState>,
    fact: PlanFact<'_>,
) -> Result<Option<i64>, WriteError> {
    let revision = writing.move_row(&PLAN_LIFECYCLE, "task_plans", plan_id, Some(from), edge)?;
    if let Some(revision) = revision {
        said(writing, plan_id, fact, revision, Json::Fields(Vec::new()))?;
    }
    Ok(revision)
}
