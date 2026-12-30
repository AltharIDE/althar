//! A plan the person holds before it begins (`hold` and `holdUnstarted`, packages/runtime/src/workflow/plans/plans.ts;
//! `holdDraft`, coordinator/coordinator.ts): one counting down stops counting, and waits for them. One started whose run has
//! begun nothing goes back to a plan as that run is taken back. One that has begun isn't held any more, and says so.

use althar_domain::PlanState;
use althar_record::Writing;
use althar_rt_store::ActError;
use althar_rt_store::reads::{first, rows};

use super::record::Plan;
use crate::runs::untouched::unstart;

/// Holds a plan that hasn't begun: whether it was held.
pub(super) fn hold(writing: &Writing<'_>, actor_id: &str, plan_id: &str) -> Result<bool, ActError> {
    let plan = Plan::now(writing, plan_id)?;
    if plan.counts_down() {
        plan.held(writing, actor_id)?;
        return Ok(true);
    }
    if plan.state != PlanState::Accepted || !unstart(writing, &plan.task, actor_id)? {
        return Ok(false);
    }
    plan.goes_back(writing, actor_id, "Plans.hold")?;
    Ok(true)
}

/// Holds a draft from its card in the coordinator's thread: what its task's plan counts down to. A draft the coordinator
/// is writing as it is held is known by its key alone, and no coordinator writes here yet: a key that names no task whose
/// card is in the thread names nothing.
pub(super) fn hold_draft(
    writing: &Writing<'_>,
    actor_id: &str,
    thread_id: &str,
    key: &str,
    task_id: Option<&str>,
) -> Result<(), ActError> {
    let named = task_id.or_else(|| key.strip_prefix("task:"));
    let counting: Option<Vec<String>> = writing.read(|connection| {
        let Some(task_id) = named else {
            return Ok::<_, ActError>(None);
        };
        let card = first(
            connection,
            "SELECT 1 FROM thread_items WHERE thread_id = ?1 AND kind = 'task' AND subject_id = ?2",
            [thread_id, task_id],
            |_| Ok(()),
        )?;
        if card.is_none() {
            return Ok(None);
        }
        let plans = rows(
            connection,
            "SELECT id FROM task_plans WHERE task_id = ?1 AND state = 'proposed' AND starts_at IS NOT NULL",
            [task_id],
            |row| row.get(0),
        )?;
        Ok(Some(plans))
    })?;
    for plan_id in counting.ok_or_else(|| ActError::not_found("draft", key))? {
        hold(writing, actor_id, &plan_id)?;
    }
    Ok(())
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
