//! What the person says of work before it goes out, of the `plans`, `reviews`, `changes`, `models` and `tasks` areas
//! (packages/runtime/src/api): a plan held, a draft discarded, and one task's own say over its project's rules.

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::policy::revisions::Reviser;
use althar_rt_workflow::{choices, drafts, places, plans};
use althar_wire::generated::{
    DiscardIssueChangesPayload, DiscardIssueDraftPayload, DiscardReviewDraftPayload,
    HoldDraftPayload, HoldPlanPayload, LineOldestFirstPayload, Places, SetReviewAfterMergePayload,
    SetTaskResolveConflictsPayload, UndoTheModelMovePayload,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::commanded::{Commanded, act};
use crate::errors::read_failed;
use crate::{Asked, lane};

/// `HoldPlan`: whether it was held.
pub async fn hold_plan(asked: Commanded<HoldPlanPayload>) -> Answered<bool> {
    act(asked, |writing, asked| {
        let by = &asked.caller.identity.actor_id;
        plans::hold(writing, by, &asked.payload.plan_id)
    })
    .await
}

/// `HoldDraft`.
pub async fn hold_draft(asked: Commanded<HoldDraftPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let by = &asked.caller.identity.actor_id;
        let task_id = given.task_id.as_deref();
        plans::hold_draft(writing, by, &given.thread_id, &given.key, task_id)
    })
    .await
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

/// `UndoTheModelMove`.
pub async fn undo_the_model_move(asked: Commanded<UndoTheModelMovePayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        choices::undo_the_model_move(writing, &asked.payload.item_id)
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
