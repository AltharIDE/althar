//! A plan the person holds before it begins (packages/runtime/src/workflow/plans/plans.ts, `hold`; coordinator/
//! coordinator.ts, `holdDraft`): one counting down stops counting, and waits for them. One started whose
//! run has begun nothing goes back to a plan as that run is taken back, which is the runs' own: refused for now. One that
//! has begun isn't held any more, and says so.

use althar_domain::{AggregateType, PlanState};
use althar_record::json::Json;
use althar_record::{Fact, Writing, set};
use althar_rt_read::standing::before_start;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

/// A plan, as far as holding it reads it.
struct Plan {
    project_id: String,
    task_id: String,
    state: PlanState,
    counting: bool,
}

fn load(writing: &Writing<'_>, plan_id: &str) -> Result<Plan, ActError> {
    writing.read(|connection| {
        let found: Option<(String, String, String, bool)> = first(
            connection,
            "SELECT project_id, task_id, state, starts_at IS NOT NULL FROM task_plans WHERE id = ?1",
            [plan_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        let (project_id, task_id, word, counting) =
            found.ok_or_else(|| ActError::not_found("plan", plan_id))?;
        let state = PlanState::from_word(&word)
            .ok_or_else(|| ReadError::unreadable("a plan", format!("in state {word}")))?;
        Ok(Plan {
            project_id,
            task_id,
            state,
            counting,
        })
    })
}

/// Holds a plan that hasn't begun: whether it was held.
pub fn hold(writing: &Writing<'_>, actor_id: &str, plan_id: &str) -> Result<bool, ActError> {
    let plan = load(writing, plan_id)?;
    if plan.state == PlanState::Accepted {
        let begun = writing.read(|connection| {
            let stands = before_start(connection, &plan.task_id).map_err(ActError::from)?;
            Ok::<_, ActError>(!stands.holdable)
        })?;
        return match begun {
            true => Ok(false),
            false => Err(ActError::owed("a run taken back as its plan is held")),
        };
    }
    if plan.state != PlanState::Proposed || !plan.counting {
        return Ok(false);
    }
    let revision = writing.change(plan_id, &set!("task_plans"; "starts_at" => None::<String>))?;
    writing.record(&Fact {
        project_id: Some(&plan.project_id),
        aggregate_type: AggregateType::TaskPlan,
        aggregate_id: plan_id,
        revision,
        kind: "task_plan.held",
        payload: Json::Fields(Vec::new()),
        actor_id,
        command_id: None,
    })?;
    touch_card(writing, &plan.task_id)?;
    Ok(true)
}

/// Holds a draft from its card in the coordinator's thread: what its task's plan counts down to. A draft the coordinator
/// is writing as it is held is known by its key alone, and no coordinator writes here yet: a key that names no task whose
/// card is in the thread names nothing.
pub fn hold_draft(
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
