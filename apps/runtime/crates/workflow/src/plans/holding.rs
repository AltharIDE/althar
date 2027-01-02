//! A plan the person holds before it begins (`hold` and `holdUnstarted`, packages/runtime/src/workflow/plans/plans.ts): one
//! counting down stops counting, and waits for them. One started whose run has begun nothing goes back to a plan as that run
//! is taken back. One a tool was to start at once, and hasn't, is theirs from now on. One that has begun isn't held any more, and says so.

use althar_domain::PlanState;
use althar_record::Writing;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Instance};

use super::record::Plan;
use super::theirs::{Which, theirs};
use crate::runs::untouched::unstart;

/// Holds a plan that hasn't begun: whether it was held.
pub(super) fn hold(
    writing: &Writing<'_>,
    (plan_id, actor_id): (&str, &str),
    instance: &Instance,
) -> Result<bool, ActError> {
    let plan = Plan::now(writing, plan_id)?;
    let waits = plan.state == PlanState::Proposed;
    if plan.counts_down() || waits && theirs(writing, Which::Plan(plan_id), instance)?.is_none() {
        plan.held(writing, actor_id)?;
        return Ok(true);
    }
    if plan.state != PlanState::Accepted || !unstart(writing, &plan.task, actor_id)? {
        return Ok(false);
    }
    plan.goes_back(writing, actor_id, "Plans.hold")?;
    Ok(true)
}

/// An acceptance with no run is not work under way: such a plan, or every one with none named, is kept as a held one. Whether
/// any was.
pub(super) fn hold_unstarted(
    writing: &Writing<'_>,
    system_id: &str,
    plan_id: Option<&str>,
) -> Result<bool, ActError> {
    let unstarted: Vec<String> = writing.read(|connection| {
        rows(
            connection,
            "SELECT p.id FROM task_plans p
                JOIN tasks k ON k.id = p.task_id AND k.state IN ('draft', 'open')
                JOIN projects o ON o.id = p.project_id AND o.archived_at IS NULL
                WHERE p.state = 'accepted' AND (?1 IS NULL OR p.id = ?1)
                  AND coalesce(json_extract(p.parameters, '$.reads'), 0) = 0
                  AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.plan_id = p.id)",
            [plan_id],
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    for plan_id in &unstarted {
        Plan::now(writing, plan_id)?.goes_back(writing, system_id, "Plans.holdUnstarted")?;
    }
    Ok(!unstarted.is_empty())
}
