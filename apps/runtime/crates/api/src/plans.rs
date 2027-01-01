//! What the person says of work before it goes out, of the `plans`, `reviews`, `changes`, `models` and `tasks` areas
//! (packages/runtime/src/api): a plan held, and one task's own say over its project's rules.

use althar_record::json::Json;
use althar_record::{Cause, fields};
use althar_rt_place::code_hosts::recorded_remotes::RemotesOf;
use althar_rt_place::policy::revisions::Reviser;
use althar_rt_read::thread::end_of;
use althar_rt_store::Lane;
use althar_rt_store::reads::first;
use althar_rt_workflow::choices;
use althar_rt_workflow::plans::{Choice, On, Reshaped};
use althar_wire::generated::{
    ApplyPresetPayload, ChangePlanPayload, FixAfterMergePayload, HoldDraftPayload, HoldPlanPayload,
    LeaveAfterMergePayload, PlacePlanPayload, PlanStep, SetReviewAfterMergePayload,
    SetTaskResolveConflictsPayload, StartPlanPayload, TaskEnd, WorkerSelection,
};
use althar_wire::server::Answered;

use crate::commanded::{Commanded, act};
use crate::errors::read_failed;

/// `HoldPlan`: whether it was held.
pub async fn hold_plan(asked: Commanded<HoldPlanPayload>) -> Answered<bool> {
    let by = &asked.caller.identity.actor_id;
    let held = asked.services.plans.hold(&asked.payload.plan_id, by);
    held.await.map_err(asked.failed())
}

/// `StartPlan`.
pub async fn start_plan(asked: Commanded<StartPlanPayload>) -> Answered<()> {
    let given = &asked.payload;
    let by = &asked.caller.identity.actor_id;
    let worker = (given.worker_id.as_ref()).map(|worker| worker.as_ref().map(worker_of));
    let started = (asked.services.plans).start(&given.plan_id, by, On::said(worker));
    started.await.map(drop).map_err(asked.failed())
}

/// `PlacePlan`: whether it was held.
pub async fn place_plan(asked: Commanded<PlacePlanPayload>) -> Answered<bool> {
    let given = &asked.payload;
    let by = &asked.caller.identity.actor_id;
    let choice = Choice {
        runs_on: given.worker_id.as_ref().map(worker_of),
        chosen_at: given.chosen_at.map(f64::from),
        model: None,
    };
    let placed = asked.services.plans.place(&given.plan_id, by, choice);
    placed.await.map_err(asked.failed())
}

/// `ChangePlan`.
pub async fn change_plan(asked: Commanded<ChangePlanPayload>) -> Answered<()> {
    let given = &asked.payload;
    let by = &asked.caller.identity.actor_id;
    let ending = |end: &Option<TaskEnd>| end.as_ref().map(|end| end.as_str().to_owned());
    let change = Reshaped {
        steps: steps_of(&given.steps),
        end: given.end.as_ref().map(ending),
        works_in: given
            .works_in
            .as_ref()
            .map(|place| place.as_str().to_owned()),
        toward: given.toward.clone(),
    };
    let changed = asked.services.plans.change(&given.plan_id, by, change);
    changed.await.map_err(asked.failed())
}

/// `ApplyPreset`: the preset's name.
pub async fn apply_preset(asked: Commanded<ApplyPresetPayload>) -> Answered<String> {
    let given = &asked.payload;
    let (services, by) = (&asked.services, &asked.caller.identity.actor_id);
    let plan_id = given.plan_id.clone();
    let of = services
        .queries
        .read(Lane::Interactive, move |connection, _| {
            let of = "SELECT project_id, task_id FROM task_plans WHERE id = ?1";
            first(connection, of, [&plan_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
        });
    // As the project says a task there ends, where the plan is one.
    let end = match of.await.map_err(read_failed("ApplyPreset"))? {
        None => None,
        Some((project, task)) => {
            let its = RemotesOf::Task(task.clone());
            services.changes.look_at_remotes(its);
            let queries = &services.queries;
            let end = queries.read_cards(Lane::Interactive, move |connection, reading| {
                end_of(connection, reading, (&project, &task))
            });
            Some(end.await.map_err(read_failed("ApplyPreset"))?)
        }
    };
    let applied = (services.plans).apply_preset(&given.plan_id, by, &given.preset, end);
    applied.await.map_err(asked.failed())
}

/// A worker as a call names it: by its id, or `auto` for any with room.
pub(crate) fn worker_of(worker: &WorkerSelection) -> &str {
    match worker {
        WorkerSelection::Text(_) => "auto",
        WorkerSelection::Text2(worker) => worker,
    }
}

/// A plan's steps, as a plan keeps them.
pub(crate) fn steps_of(steps: &[PlanStep]) -> Vec<Json> {
    let kept = |step: &PlanStep| {
        fields! {
            "key" => step.key.as_str(),
            "agentId" => step.agent_id.as_str(),
            "model" => step.model.clone(),
            "effort" if step.effort.clone(),
            "skipped" => step.skipped,
        }
    };
    steps.iter().map(kept).collect()
}

/// `HoldDraft`.
pub async fn hold_draft(asked: Commanded<HoldDraftPayload>) -> Answered<()> {
    let given = &asked.payload;
    let by = &asked.caller.identity.actor_id;
    let task_id = given.task_id.as_deref();
    let held = (asked.services.drafting).hold(by, &given.thread_id, &given.key, task_id);
    held.await.map_err(asked.failed())
}

/// `SetTaskResolveConflicts`.
pub async fn set_task_resolve_conflicts(
    asked: Commanded<SetTaskResolveConflictsPayload>,
) -> Answered<()> {
    let (services, task) = (asked.services.clone(), asked.payload.task_id.clone());
    let acting = act(asked, |writing, asked| {
        let given = &asked.payload;
        let (task_id, resolves) = (given.task_id.as_str(), given.resolve_conflicts);
        let payload = fields! {
            "taskId" => task_id,
            "resolveConflicts" => resolves.map_or(Json::Null, Json::from),
        };
        let envelope = asked.envelope("task.set_conflicts", payload);
        let by = Reviser {
            instance: asked.instance(),
            actor_id: &asked.caller.identity.actor_id,
        };
        choices::resolve_conflicts(writing, &by, &envelope, task_id, resolves)
    });
    if acting.await? {
        services.changes.resolves_conflicts(task.to_string());
    }
    Ok(())
}

/// `SetReviewAfterMerge`.
pub async fn set_review_after_merge(asked: Commanded<SetReviewAfterMergePayload>) -> Answered<()> {
    let given = &asked.payload;
    let review = given.review.as_ref().map(|review| review.as_str());
    let payload = fields! { "taskId" => given.task_id.as_str() };
    let said = asked.envelope("task.skip_review", payload);
    let runs = &asked.services.runs;
    let chosen = runs.review_after_merge(&given.task_id, review, said);
    chosen.await.map_err(asked.failed())
}

/// `FixAfterMerge`: what a review after a merge found goes to the lead, and once its turn is over its fix ships as the next pull
/// request.
pub async fn fix_after_merge(asked: Commanded<FixAfterMergePayload>) -> Answered<()> {
    let (services, given) = (&asked.services, &asked.payload);
    let (changes, task_id) = (services.changes.clone(), given.task_id.clone());
    // The person's, and no part of answering them: it ships long after this is over.
    let theirs = Cause {
        command_id: None,
        ..asked.cause()
    };
    let ships = async move {
        if let Err(error) = Box::pin(changes.ship(theirs, task_id, None, None)).await {
            tracing::warn!(%error, "Could not ship a fix after a merge");
        }
    };
    let fixing =
        (services.merge_reviews).fix(&given.task_id, given.url.as_deref(), Box::pin(ships));
    Box::pin(fixing).await.map_err(asked.failed())
}

/// `LeaveAfterMerge`: what it found stays as it is.
pub async fn leave_after_merge(asked: Commanded<LeaveAfterMergePayload>) -> Answered<()> {
    let given = &asked.payload;
    let left = (asked.services.merge_reviews).leave(&given.task_id, given.url.as_deref());
    left.await.map_err(asked.failed())
}
