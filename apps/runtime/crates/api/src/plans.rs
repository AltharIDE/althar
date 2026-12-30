//! What the person says of work before it goes out, of the `plans`, `reviews`, `changes`, `models` and `tasks` areas
//! (packages/runtime/src/api): a plan held, a draft discarded, and one task's own say over its project's rules.

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::policy::revisions::Reviser;
use althar_rt_read::thread::end_of;
use althar_rt_store::Lane;
use althar_rt_store::reads::first;
use althar_rt_workflow::plans::{Choice, On, Reshaped};
use althar_rt_workflow::{choices, drafts, places};
use althar_wire::generated::{
    ApplyPresetPayload, ChangePlanPayload, DiscardIssueChangesPayload, DiscardIssueDraftPayload,
    DiscardReviewDraftPayload, HoldDraftPayload, HoldPlanPayload, LineOldestFirstPayload,
    PlacePlanPayload, Places, PlanStep, SetReviewAfterMergePayload, SetTaskResolveConflictsPayload,
    StartPlanPayload, TaskEnd, WorkerSelection,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::commanded::{Commanded, act};
use crate::errors::read_failed;
use crate::{Asked, lane};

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
    // As the project says a task there ends, where the plan is one.
    let end = services
        .queries
        .read_cards(Lane::Interactive, move |connection, reading| {
            let of = "SELECT project_id, task_id FROM task_plans WHERE id = ?1";
            let of: Option<(String, String)> = first(connection, of, [&plan_id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
            of.map(|(project, task)| end_of(connection, reading, (&project, &task)))
                .transpose()
        });
    let end = end.await.map_err(read_failed("ApplyPreset"))?;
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
    let held = (asked.services.plans).hold_draft(by, &given.thread_id, &given.key, task_id);
    held.await.map_err(asked.failed())
}

/// `DiscardReviewDraft`.
pub async fn discard_review_draft(asked: Commanded<DiscardReviewDraftPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let by = &asked.caller.identity.actor_id;
        drafts::discard_review(writing, by, &asked.payload.draft_id)
    })
    .await
}

/// `DiscardIssueDraft`.
pub async fn discard_issue_draft(asked: Commanded<DiscardIssueDraftPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let by = &asked.caller.identity.actor_id;
        drafts::discard_issue(writing, by, &asked.payload.draft_id)
    })
    .await
}

/// `DiscardIssueChanges`.
pub async fn discard_issue_changes(asked: Commanded<DiscardIssueChangesPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let by = &asked.caller.identity.actor_id;
        drafts::discard_changes(writing, by, &asked.payload.changes_id)
    })
    .await
}

/// `SetTaskResolveConflicts`.
pub async fn set_task_resolve_conflicts(
    asked: Commanded<SetTaskResolveConflictsPayload>,
) -> Answered<()> {
    act(asked, |writing, asked| {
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
    })
    .await
}

/// `SetReviewAfterMerge`.
pub async fn set_review_after_merge(asked: Commanded<SetReviewAfterMergePayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let by = &asked.caller.identity.actor_id;
        let review = given.review.as_ref().map(|review| review.as_str());
        choices::review_after_merge(writing, by, &given.task_id, review)
    })
    .await
}

/// `LineOldestFirst`.
pub async fn line_oldest_first(asked: Commanded<LineOldestFirstPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        places::oldest_first(writing, &asked.payload.project_id)
    })
    .await
}

/// `GetPlaces`: none taken, with no agent at work.
pub async fn get_places((services, caller, _): Asked<NoPayload>) -> Answered<Places> {
    let read = services.queries.read(lane(&caller), |connection, reading| {
        places::none_at_work(connection)?;
        let at_once = places::at_once(connection, reading.config.machine)?;
        Ok(Places {
            busy: 0,
            configured: at_once.count,
            at_once: at_once.count,
            why: None,
            waiting: 0,
            on_workers: Some(0),
            extra: Default::default(),
        })
    });
    read.await.map_err(read_failed("GetPlaces"))
}
