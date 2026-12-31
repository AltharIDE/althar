//! What an agent drafted that goes outside only on the person's word, of the `reviews` and `plans` areas
//! (packages/runtime/src/api/reviews.ts and plans.ts): a review, an issue and changes to issues, each changed, sent or
//! discarded from its card; how the person wants issues' cards; and whether a task does all of an issue or a part of it.

use althar_record::json::sha256_hex;
use althar_record::{Envelope, fields};
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rt_workflow::drafts::{CommentEdit, IssueEdit, ReviewEdit};
use althar_wire::generated::{
    ApplyIssueChangesPayload, ChangeIssueDraftPayload, ChangeReviewDraftPayload,
    DiscardIssueChangesPayload, DiscardIssueDraftPayload, DiscardReviewDraftPayload,
    Disposition as WireDisposition, FileIssueDraftPayload, IssuePriority, PostReviewDraftPayload,
    PreferIssueCardsPayload, SetTaskIssuePartPayload,
};
use althar_wire::server::Answered;

use crate::commanded::Commanded;
use crate::sending::sender;
use crate::sessions::session_failed;

/// `ChangeReviewDraft`.
pub async fn change_review_draft(asked: Commanded<ChangeReviewDraftPayload>) -> Answered<()> {
    let given = &asked.payload;
    let comments = given.comments.iter().flatten().map(|comment| CommentEdit {
        id: comment.id.clone(),
        kept: comment.kept,
        body: comment.body.clone(),
    });
    let edit = ReviewEdit {
        verdict: (given.verdict.as_ref()).map(|verdict| verdict.as_str().to_owned()),
        summary: given.summary.clone(),
        comments: comments.collect(),
    };
    let by = &asked.caller.identity.actor_id;
    let changed = (asked.services.drafts).change_review(by, &given.draft_id, edit);
    changed.await.map_err(asked.failed())
}

/// `PostReviewDraft`: at the revision the person had before them.
pub async fn post_review_draft(asked: Commanded<PostReviewDraftPayload>) -> Answered<()> {
    let given = &asked.payload;
    let by = &asked.caller.identity.actor_id;
    let posted = (asked.services.drafts).post_review(by, &given.draft_id, given.revision);
    posted.await.map_err(asked.failed())
}

/// `DiscardReviewDraft`.
pub async fn discard_review_draft(asked: Commanded<DiscardReviewDraftPayload>) -> Answered<()> {
    let by = &asked.caller.identity.actor_id;
    let discarded = (asked.services.drafts).discard_review(by, &asked.payload.draft_id);
    discarded.await.map_err(asked.failed())
}

/// `ChangeIssueDraft`.
pub async fn change_issue_draft(asked: Commanded<ChangeIssueDraftPayload>) -> Answered<()> {
    let given = &asked.payload;
    let said =
        |priority: &Option<IssuePriority>| (priority.as_ref()).map(|one| one.as_str().to_owned());
    let edit = IssueEdit {
        title: given.title.clone(),
        body: given.body.clone(),
        labels: given.labels.clone(),
        priority: given.priority.as_ref().map(said),
    };
    let by = &asked.caller.identity.actor_id;
    let changed = (asked.services.drafts).change_issue(by, &given.draft_id, edit);
    changed.await.map_err(asked.failed())
}

/// `FileIssueDraft`: at the revision the person had before them.
pub async fn file_issue_draft(asked: Commanded<FileIssueDraftPayload>) -> Answered<()> {
    let given = &asked.payload;
    let by = &asked.caller.identity.actor_id;
    let filed = (asked.services.drafts).file_issue(by, &given.draft_id, given.revision);
    filed.await.map_err(asked.failed())
}

/// `DiscardIssueDraft`.
pub async fn discard_issue_draft(asked: Commanded<DiscardIssueDraftPayload>) -> Answered<()> {
    let by = &asked.caller.identity.actor_id;
    let discarded = (asked.services.drafts).discard_issue(by, &asked.payload.draft_id);
    discarded.await.map_err(asked.failed())
}

/// `ApplyIssueChanges`.
pub async fn apply_issue_changes(asked: Commanded<ApplyIssueChangesPayload>) -> Answered<()> {
    let by = &asked.caller.identity.actor_id;
    let applied = (asked.services.drafts).apply_changes(by, &asked.payload.changes_id);
    applied.await.map_err(asked.failed())
}

/// `DiscardIssueChanges`.
pub async fn discard_issue_changes(asked: Commanded<DiscardIssueChangesPayload>) -> Answered<()> {
    let by = &asked.caller.identity.actor_id;
    let discarded = (asked.services.drafts).discard_changes(by, &asked.payload.changes_id);
    discarded.await.map_err(asked.failed())
}

/// `SetTaskIssuePart`.
pub async fn set_task_issue_part(asked: Commanded<SetTaskIssuePartPayload>) -> Answered<()> {
    let given = &asked.payload;
    let changes = &asked.services.changes;
    let set = changes.set_issue_part(&given.task_id, given.part_of, given.issue.clone());
    set.await.map_err(asked.failed())
}

/// What an issue card's Always file at once and Always ask first say: to the coordinator, as the person, and to a task's lead.
const AT_ONCE: [&str; 2] = [
    "From now on, file and change issues at once, without a card for me first. Keep that as a note.",
    "The person wants issues filed and changed at once from now on: use draft_issue’s file_now and change_issue’s at_once. Each card is the record of it.",
];
const ASK_FIRST: [&str; 2] = [
    "From now on, ask me first: each issue, and each change to one, as a card for me to file or apply. Keep that as a note.",
    "The person wants to be asked first from now on: each issue, and each change to one, as a card for them to file or apply.",
];

/// `PreferIssueCards`: said to the coordinator as the person said it, from an issue's card, which keeps it as one of the
/// project's notes.
pub async fn prefer_issue_cards(asked: Commanded<PreferIssueCardsPayload>) -> Answered<()> {
    let tag = asked.caller.rules.tag;
    let preferred = preferring(&asked).await;
    preferred.map_err(session_failed(&asked.services, tag))
}

async fn preferring(asked: &Commanded<PreferIssueCardsPayload>) -> Result<(), SessionError> {
    let services = &asked.services;
    let at_once = asked.payload.at_once;
    let thread_id = asked.payload.thread_id.as_str();
    let [body, to_lead] = if at_once { AT_ONCE } else { ASK_FIRST };
    let (home, leads) = said_from(asked).await?;
    let disposition = WireDisposition::AfterCurrent.as_str();
    let payload =
        fields! { "threadId" => home.as_str(), "body" => body, "disposition" => disposition };
    let message = Message {
        sender: sender(&asked.caller.identity),
        ..Message::of(asked.envelope("thread.send", payload), &home, body)
    };
    services.coordinator.say(message).await?;
    if !leads {
        return Ok(());
    }
    // A task's lead, where it was said on its card, hears it now: its brief had the notes as they were. Under a command made of
    // the person's, so a retry of theirs is a retry of it too.
    let once = sha256_hex(&format!("{}\0to its lead", asked.command_id));
    let envelope = Envelope {
        command_id: format!("cmd_{}", &once[..32]),
        actor_id: asked.instance().system_id.clone(),
        device_id: asked.instance().device_id.clone(),
        ..asked.envelope(
            "thread.send",
            fields! { "threadId" => thread_id, "preferIssueCards" => at_once },
        )
    };
    let message = Message {
        quiet: true,
        ..Message::of(envelope, thread_id, to_lead)
    };
    Ok(services.sessions.send(message).await.map(drop)?)
}

/// The coordinator's thread of the project a thread is in, and whether that thread is the lead's of an open task.
async fn said_from(asked: &Commanded<PreferIssueCardsPayload>) -> Result<(String, bool), ActError> {
    let id = asked.payload.thread_id.clone();
    let read = (asked.services.queries).read(Lane::Interactive, move |connection, _| {
        let of = "SELECT project_id, kind = 'task' AND EXISTS
              (SELECT 1 FROM tasks WHERE tasks.id = threads.task_id AND tasks.state = 'open')
            FROM threads WHERE id = ?1";
        let of: Option<(String, bool)> =
            first(connection, of, [&id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let (project, leads) = of.ok_or_else(|| ReadError::not_found("thread", &id))?;
        let home = "SELECT id FROM threads WHERE project_id = ?1 AND kind = 'coordinator' LIMIT 1";
        let home = first(connection, home, [&project], |row| row.get(0))?;
        let home = home.ok_or_else(|| ReadError::not_found("coordinator thread", &project))?;
        Ok((home, leads))
    });
    Ok(read.await?)
}
