//! What an earlier launch left being sent, settled as the next starts (packages/runtime/src/workflow/reviews/reviews.ts and
//! coordinator/issueDrafts.ts, as each is made): a draft Althar closed while sending may or may not be on its host or its
//! tracker, so it says so, for the person to look before sending it again. Nothing is sent, or sent again.

use althar_domain::{AggregateType, IssueDraftState, ReviewDraftState, TaskState, ThreadItemKind};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::issue_drafts::move_issue_draft_from;
use althar_record::states::review_drafts::move_review_draft_from;
use althar_record::states::tasks::move_task;
use althar_record::states::{Move, MoveFrom};
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_place::going::Going;
use althar_rt_store::cards::{touch_card, touch_task};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, Reads};

use super::{ISSUE, REVIEW, Stands, Waiting, load};

const POSTING: &str = "SELECT id FROM review_drafts WHERE state = 'posting'";
const FILING: &str = "SELECT id FROM issue_drafts WHERE state IN ('filing', 'waiting')";

/// A review posted whose task an older Althar closed before settling it, unless it was settled or reopened since.
const POSTED: &str = "SELECT d.id FROM tasks k
    JOIN review_drafts d ON d.id = (SELECT id FROM review_drafts WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1)
    JOIN record_events p ON p.aggregate_type = 'review_draft' AND p.aggregate_id = d.id AND p.type = 'review_draft.posted'
    WHERE k.state = 'open' AND d.state = 'posted'
      AND NOT EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'task' AND e.aggregate_id = k.id
        AND e.type IN ('task.done', 'task.reopened') AND e.sequence > p.sequence)";

/// Settles every draft left being sent, and every task a posted review should have settled. One that can't be is logged and
/// left, and keeps none of the others back.
pub async fn settle_left(ledger: &Ledger, going: &dyn Going, system_id: &str) {
    for id in left(ledger, POSTING).await {
        let system = system_id.to_owned();
        let settled = ledger.write(None, move |writing| posting(writing, &system, &id));
        logged(settled.await, "a review draft left being posted");
    }
    for id in left(ledger, POSTED).await {
        let system = system_id.to_owned();
        let settled = ledger.write(None, move |writing| posted(writing, &system, &id));
        let settled = logged(settled.await, "a review left posted on an open task");
        if let Some((project_id, task_id)) = settled.flatten() {
            going.task_settled(project_id, task_id, false).await;
        }
    }
    for id in left(ledger, FILING).await {
        let system = system_id.to_owned();
        let settled = ledger.write(None, move |writing| filing(writing, &system, &id));
        logged(settled.await, "an issue draft left being filed");
    }
}

fn logged<T>(settled: Result<T, ActError>, what: &str) -> Option<T> {
    settled
        .inspect_err(|error| tracing::warn!(error = %error, "Could not settle {what}"))
        .ok()
}

async fn left(ledger: &Ledger, sql: &'static str) -> Vec<String> {
    let read = move |connection: &Connection| rows(connection, sql, [], |row| row.get(0));
    let reads = Reads::new(ledger.store().clone());
    let read = reads.run(Lane::Interactive, read).await;
    logged(read.map_err(ActError::from), "what was left").unwrap_or_default()
}

fn posting(writing: &Writing<'_>, system_id: &str, draft_id: &str) -> Result<(), ActError> {
    use ReviewDraftState as State;
    const ERROR: &str = "Althar closed while posting this. Look on the pull request for it before you post it again.";
    let row: Waiting<State> = load(writing, "review draft", REVIEW, draft_id)?;
    let edge = Move {
        to: State::Uncertain,
        set: set!("review_drafts"; "error" => ERROR.to_owned(), "updated_at" => writing.timestamp()?),
        by: "Reviews.review_draft.uncertain",
    };
    let from = &[State::Posting];
    let Some(revision) = move_review_draft_from(writing, draft_id, MoveFrom { from, edge })? else {
        return Ok(());
    };
    let kind = (
        AggregateType::ReviewDraft,
        ThreadItemKind::ReviewDraft,
        "review_draft.uncertain",
    );
    let stands = Stands {
        state: "uncertain",
        error: Some(ERROR),
    };
    let draft = (draft_id, revision);
    row.became(writing, system_id, kind, draft, stands, |card| {
        card.set("revision", revision);
    })?;
    touch_card(writing, row.beside.as_deref().unwrap_or_default())
}

/// One it closed while it waited was never sent: not filed, to file again.
fn filing(writing: &Writing<'_>, system_id: &str, draft_id: &str) -> Result<(), ActError> {
    use IssueDraftState as State;
    let row: Waiting<State> = load(writing, "issue draft", ISSUE, draft_id)?;
    let tracker: String = writing.read(|connection| {
        let sql = "SELECT tracker_name FROM issue_drafts WHERE id = ?1";
        let tracker = first(connection, sql, [draft_id], |row| row.get(0))?;
        Ok::<_, ActError>(tracker.unwrap_or_default())
    })?;
    let at = writing.timestamp()?;
    let (to, state, kind, by, error) = match row.state {
        State::Filing => (
            State::Uncertain,
            "uncertain",
            "issue_draft.uncertain",
            "IssueDrafts.issue_draft.uncertain",
            format!(
                "Althar closed while filing this. Look on {tracker} for it before you file it again."
            ),
        ),
        State::Waiting => (
            State::Failed,
            "failed",
            "issue_draft.failed",
            "IssueDrafts.issue_draft.failed",
            format!(
                "Althar closed before it asked {tracker}, so nothing was filed. File it again."
            ),
        ),
        _ => return Ok(()),
    };
    let set = match to {
        State::Failed => set!("issue_drafts";
            "error" => error.clone(),
            "waiting_until" => None::<String>,
            "updated_at" => at,
        ),
        _ => set!("issue_drafts"; "error" => error.clone(), "updated_at" => at),
    };
    let (from, edge) = (&[row.state], Move { to, set, by });
    let Some(revision) = move_issue_draft_from(writing, draft_id, MoveFrom { from, edge })? else {
        return Ok(());
    };
    let kind = (AggregateType::IssueDraft, ThreadItemKind::IssueDraft, kind);
    let stands = Stands {
        state,
        error: Some(&error),
    };
    let draft = (draft_id, revision);
    row.became(writing, system_id, kind, draft, stands, |card| {
        card.set("waitingUntil", Json::Null);
        card.set("revision", revision);
    })
}

/// Settles a review's task, its review posted (`settle`): which, where it did. One with work of its own settles once that is
/// done.
fn posted(
    writing: &Writing<'_>,
    system_id: &str,
    draft_id: &str,
) -> Result<Option<(String, String)>, ActError> {
    let sql = "SELECT d.project_id, d.task_id, d.review_url FROM review_drafts d
        JOIN tasks k ON k.id = d.task_id AND k.state = 'open'
        WHERE d.id = ?1 AND d.project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)
          AND NOT EXISTS (SELECT 1 FROM folders WHERE task_id = k.id AND access = 'write' AND state <> 'cleaned')";
    let found: Option<(String, String, Option<String>)> = writing.read(|connection| {
        first(connection, sql, [draft_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .map_err(ActError::from)
    })?;
    let Some((project_id, task_id, url)) = found else {
        return Ok(None);
    };
    let done = Move {
        to: TaskState::Done,
        set: set!("tasks"; "settled_at" => writing.timestamp()?),
        by: "Reviews.settle",
    };
    let revision = move_task(writing, &task_id, done)?;
    writing.record(&Fact {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: &task_id,
        revision,
        kind: "task.done",
        payload: fields! { "reviewed" => url.map_or(Json::Null, Json::from) },
        actor_id: system_id,
        command_id: None,
    })?;
    touch_task(writing, &task_id)?;
    Ok(Some((project_id, task_id)))
}
