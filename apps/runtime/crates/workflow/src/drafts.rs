//! What waits on the person to go out, discarded: a review's draft (packages/runtime/src/workflow/reviews/reviews.ts), an
//! issue's (coordinator/issueDrafts.ts) and a card of changes to issues (workflow/tasks/issueChanges.ts). Nothing is sent
//! to any host: the row says it is discarded, and its card with it, in one transaction.
//!
//! What a launch left being sent is settled as the next starts ([`settle_left`]).
//!
//! A lead hears what became of its own draft in its next turn, which starts one: one that would hear is refused for now.

mod left;

use althar_domain::{
    AggregateType, IssueChangeState, IssueDraftState, ReviewDraftState, ThreadItemKind, Vocabulary,
};
use althar_kit::errors::{ChangesClosedState, DraftClosedState, ErrorCode, ReviewDraftClosedState};
use althar_record::json::Json;
use althar_record::states::issue_changes::move_issue_changes_from;
use althar_record::states::issue_drafts::move_issue_draft_from;
use althar_record::states::review_drafts::move_review_draft_from;
use althar_record::states::{Move, MoveFrom};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{Content, update_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

pub use left::settle_left;

/// A review's draft as it is read: gone where its project went.
const REVIEW: &str = "SELECT project_id, thread_id, state, task_id FROM review_drafts
          WHERE id = ?1 AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)";

/// An issue's.
const ISSUE: &str = "SELECT project_id, thread_id, state, NULL FROM issue_drafts
          WHERE id = ?1 AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)";

/// What waits on the person, as it stands.
struct Waiting<S> {
    project_id: String,
    thread_id: String,
    state: S,
    /// The task whose card reads it, or who proposed it: what each kind says beside its state.
    beside: Option<String>,
}

/// Reads what waits by its id: gone where it isn't there, or its project went.
fn load<S: Vocabulary>(
    writing: &Writing<'_>,
    kind: &'static str,
    sql: &'static str,
    id: &str,
) -> Result<Waiting<S>, ActError> {
    writing.read(|connection| {
        let found: Option<(String, String, String, Option<String>)> =
            first(connection, sql, [id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?;
        let (project_id, thread_id, word, beside) =
            found.ok_or_else(|| ActError::not_found(kind, id))?;
        let unread = || ReadError::unreadable(kind, format!("in state {word}"));
        let state = S::from_word(&word).ok_or_else(unread)?;
        Ok(Waiting {
            project_id,
            thread_id,
            state,
            beside,
        })
    })
}

/// How it stands now, as its card says it: its state, and what went wrong.
struct Stands<'a> {
    state: &'a str,
    error: Option<&'a str>,
}

const DISCARDED: Stands<'static> = Stands {
    state: "discarded",
    error: None,
};

impl<S> Waiting<S> {
    /// Records what became of it, and shows it on its card: what else the card says of it stays as it was, as nothing else
    /// of it changed.
    fn became(
        &self,
        writing: &Writing<'_>,
        actor_id: &str,
        (aggregate_type, card, kind): (AggregateType, ThreadItemKind, &'static str),
        (id, revision): (&str, i64),
        Stands { state, error }: Stands<'_>,
        also: impl Fn(&mut Content),
    ) -> Result<(), ActError> {
        writing.record(&Fact {
            project_id: Some(&self.project_id),
            aggregate_type,
            aggregate_id: id,
            revision,
            kind,
            payload: match error {
                Some(error) => fields! { "error" => error },
                None => Json::Fields(Vec::new()),
            },
            actor_id,
            command_id: None,
        })?;
        let items: Vec<(String, String)> = writing.read(|connection| {
            rows(
                connection,
                "SELECT id, content FROM thread_items WHERE thread_id = ?1 AND kind = ?2 AND subject_id = ?3",
                [self.thread_id.as_str(), card.as_str(), id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(ActError::from)
        })?;
        for (item_id, kept) in items {
            let Some(mut content) = Content::read(card, &kept) else {
                continue;
            };
            content.set("state", state);
            content.set("error", error.map_or(Json::Null, Json::from));
            also(&mut content);
            update_item(writing, &self.project_id, &item_id, &content)?;
        }
        Ok(())
    }

    /// Whether its thread is an open task's lead's, who would be told.
    fn told(&self, writing: &Writing<'_>) -> Result<bool, ActError> {
        let sql = "SELECT 1 FROM threads t JOIN tasks k ON k.id = t.task_id
        WHERE t.id = ?1 AND t.kind = 'task' AND k.state = 'open'";
        writing.read(|connection| {
            let found = first(connection, sql, [&self.thread_id], |_| Ok(()))?;
            Ok(found.is_some())
        })
    }
}

/// Discards a review's draft: nothing is posted, and the task's card is read again, as its findings and verdict are read
/// from the draft.
pub fn discard_review(
    writing: &Writing<'_>,
    actor_id: &str,
    draft_id: &str,
) -> Result<(), ActError> {
    use ReviewDraftState as State;
    let row: Waiting<State> = load(writing, "review draft", REVIEW, draft_id)?;
    if !matches!(row.state, State::Pending | State::Failed | State::Uncertain) {
        let state = match row.state {
            State::Posted => Some(ReviewDraftClosedState::Posted),
            State::Discarded => Some(ReviewDraftClosedState::Discarded),
            State::Posting => Some(ReviewDraftClosedState::Posting),
            _ => None,
        };
        return Err(ErrorCode::ReviewDraftClosed { state }.into());
    }
    let at = writing.timestamp()?;
    let edge = Move {
        to: State::Discarded,
        set: set!("review_drafts"; "error" => None::<String>, "decided_at" => at.clone(), "updated_at" => at),
        by: "Reviews.review_draft.discarded",
    };
    let from = &[row.state];
    let Some(revision) = move_review_draft_from(writing, draft_id, MoveFrom { from, edge })? else {
        return Ok(());
    };
    let kind = (
        AggregateType::ReviewDraft,
        ThreadItemKind::ReviewDraft,
        "review_draft.discarded",
    );
    row.became(
        writing,
        actor_id,
        kind,
        (draft_id, revision),
        DISCARDED,
        |card| {
            card.set("revision", revision);
        },
    )?;
    touch_card(writing, row.beside.as_deref().unwrap_or_default())
}

/// Discards an issue's draft: nothing is filed.
pub fn discard_issue(
    writing: &Writing<'_>,
    actor_id: &str,
    draft_id: &str,
) -> Result<(), ActError> {
    use IssueDraftState as State;
    let row: Waiting<State> = load(writing, "issue draft", ISSUE, draft_id)?;
    let state = match row.state {
        State::Filed => Some(DraftClosedState::Filed),
        State::Discarded => Some(DraftClosedState::Discarded),
        State::Filing => Some(DraftClosedState::Filing),
        _ => None,
    };
    if state.is_some() {
        return Err(ErrorCode::DraftClosed { state }.into());
    }
    let at = writing.timestamp()?;
    let edge = Move {
        to: State::Discarded,
        set: set!("issue_drafts"; "error" => None::<String>, "waiting_until" => None::<String>, "decided_at" => at.clone(), "updated_at" => at),
        by: "IssueDrafts.issue_draft.discarded",
    };
    let from = &[row.state];
    let Some(revision) = move_issue_draft_from(writing, draft_id, MoveFrom { from, edge })? else {
        return Ok(());
    };
    let kind = (
        AggregateType::IssueDraft,
        ThreadItemKind::IssueDraft,
        "issue_draft.discarded",
    );
    row.became(
        writing,
        actor_id,
        kind,
        (draft_id, revision),
        DISCARDED,
        |card| {
            card.set("waitingUntil", Json::Null);
            card.set("revision", revision);
        },
    )?;
    if row.told(writing)? {
        return Err(ActError::owed(
            "telling a lead its issue draft was discarded",
        ));
    }
    Ok(())
}

/// Discards a card of changes to issues: nothing changes on any tracker.
pub fn discard_changes(
    writing: &Writing<'_>,
    actor_id: &str,
    changes_id: &str,
) -> Result<(), ActError> {
    use IssueChangeState as State;
    let row: Waiting<State> = load(
        writing,
        "issue changes",
        "SELECT project_id, thread_id, state, proposed_by FROM issue_changes
          WHERE id = ?1 AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)",
        changes_id,
    )?;
    let at = writing.timestamp()?;
    let edge = Move {
        to: State::Discarded,
        set: set!("issue_changes"; "error" => None::<String>, "decided_at" => at.clone(), "updated_at" => at),
        by: "IssueChanges.issue_change.discarded",
    };
    let from = &[State::Pending, State::Failed];
    let moved = move_issue_changes_from(writing, changes_id, MoveFrom { from, edge })?;
    let Some(revision) = moved else {
        let state = match row.state {
            State::Applied => Some(ChangesClosedState::Applied),
            State::Discarded => Some(ChangesClosedState::Discarded),
            State::Applying => Some(ChangesClosedState::Applying),
            _ => None,
        };
        return Err(ErrorCode::ChangesClosed { state }.into());
    };
    let kind = (
        AggregateType::IssueChange,
        ThreadItemKind::IssueChanges,
        "issue_change.discarded",
    );
    row.became(
        writing,
        actor_id,
        kind,
        (changes_id, revision),
        DISCARDED,
        |_| {},
    )?;
    if row.beside.as_deref() == Some("lead") && row.told(writing)? {
        return Err(ActError::owed(
            "telling a lead its changes to an issue were discarded",
        ));
    }
    Ok(())
}
