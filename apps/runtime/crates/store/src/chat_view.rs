//! What a project's chat shows (packages/runtime/src/store/threads/chatView.ts; docs/decisions/101): clearing the view marks
//! the coordinator's thread where the cleared view begins. Its items stay, and what is still open is carried in. Show
//! earlier opens what came before the mark, and Undo takes the mark away. The mark is the thread's, so every window agrees.

use althar_domain::AggregateType;
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::{Envelope, Fact, Writing, set};

use crate::acts::ActError;
use crate::reads::first;

/// SQL over a thread item `i`: it is still open, so it stays whatever is cleared (`OPEN_ITEM`).
macro_rules! open_item {
    () => {
        "(
  (i.kind = 'task' AND EXISTS (SELECT 1 FROM tasks k WHERE k.id = i.subject_id AND k.state IN ('draft', 'open')))
  OR (i.kind = 'issue_draft' AND EXISTS (SELECT 1 FROM issue_drafts d WHERE d.id = i.subject_id AND d.state = 'pending'))
  OR (i.kind = 'issue_changes' AND EXISTS (SELECT 1 FROM issue_changes c WHERE c.id = i.subject_id AND c.state = 'pending'))
  OR (i.kind = 'question' AND EXISTS (SELECT 1 FROM attention_requests a WHERE a.id = i.subject_id AND a.state = 'open'))
  OR (i.kind = 'task_ask' AND json_extract(i.content, '$.state') = 'open')
  OR (i.kind = 'setting' AND EXISTS (SELECT 1 FROM setting_changes s WHERE s.item_id = i.id AND s.state = 'asked'))
  OR (i.kind = 'automation' AND (EXISTS (SELECT 1 FROM automations m WHERE m.id = i.subject_id AND m.state = 'proposed')
    OR json_extract(i.content, '$.ask.done') = 0))
)"
    };
}

/// SQL over a thread item `i`: the line a forgotten conversation leaves, which is no conversation to clear (`FRESH_LINE`).
macro_rules! fresh_line {
    () => {
        "(i.kind = 'notice' AND json_extract(i.content, '$.source') = 'runtime' AND json_extract(i.content, '$.title') = 'Fresh session')"
    };
}

/// A coordinator's thread: whose it is, where its cleared view begins, and whether what came before that is open.
struct Thread {
    project_id: String,
    view_from: Option<i64>,
    earlier_shown: bool,
}

/// The coordinator thread's own row; anything else is not a thread whose chat is cleared.
fn standing(writing: &Writing<'_>, thread_id: &str) -> Result<Thread, ActError> {
    writing.read(|connection| {
        first(
            connection,
            "SELECT project_id, view_from, earlier_shown FROM threads WHERE id = ?1 AND kind = 'coordinator'",
            [thread_id],
            |row| {
                Ok(Thread {
                    project_id: row.get(0)?,
                    view_from: row.get(1)?,
                    earlier_shown: row.get(2)?,
                })
            },
        )?
        .ok_or_else(|| ActError::not_found("coordinator thread", thread_id))
    })
}

/// Records a change to the thread's mark, and tells the windows.
fn mark(
    writing: &Writing<'_>,
    envelope: &Envelope,
    thread_id: &str,
    project_id: &str,
    (view_from, earlier_shown): (Option<i64>, bool),
    kind: &'static str,
) -> Result<(), ActError> {
    let columns = set!("threads";
        "view_from" => view_from,
        "earlier_shown" => i64::from(earlier_shown),
    );
    let revision = writing.change(thread_id, &columns)?;
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Thread,
        aggregate_id: thread_id,
        revision,
        kind,
        payload: Json::Fields(Vec::new()),
        actor_id: &envelope.actor_id,
        command_id: Some(&envelope.command_id),
    })?;
    Ok(())
}

/// Clears the view: the thread begins after its last item. Refused where nothing in the view is left to clear.
pub fn clear(writing: &Writing<'_>, envelope: &Envelope, thread_id: &str) -> Result<(), ActError> {
    let thread = standing(writing, thread_id)?;
    writing.once(envelope, Some(&thread.project_id), || {
        let (clearable, next): (bool, i64) = writing.read::<_, ActError>(|connection| {
            // What a person reads in the thread as the conversation (`CONVERSATION`), from where the view begins.
            let read = first(
                connection,
                concat!(
                    "SELECT EXISTS (SELECT 1 FROM thread_items i LEFT JOIN user_inputs u ON u.id = i.user_input_id
                WHERE i.thread_id = ?1 AND i.sequence >= ?2 AND (u.state IS NULL OR u.state <> 'withdrawn') AND NOT ",
                    open_item!(),
                    " AND NOT ",
                    fresh_line!(),
                    "), (SELECT coalesce(max(sequence), 0) + 1 FROM thread_items WHERE thread_id = ?1)"
                ),
                (thread_id, thread.view_from.unwrap_or(1)),
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            Ok(read.unwrap_or((false, 1)))
        })?;
        if !clearable {
            return Err(ErrorCode::NothingToClear.into());
        }
        mark(
            writing,
            envelope,
            thread_id,
            &thread.project_id,
            (Some(next), false),
            "thread.view_cleared",
        )
    })
}

/// Opens the conversation before the mark in the thread's place, or puts it away; nothing where the view is whole.
pub fn show_earlier(
    writing: &Writing<'_>,
    envelope: &Envelope,
    thread_id: &str,
    open: bool,
) -> Result<(), ActError> {
    let thread = standing(writing, thread_id)?;
    writing.once(envelope, Some(&thread.project_id), || {
        if thread.view_from.is_none() || thread.earlier_shown == open {
            return Ok(());
        }
        let kind = match open {
            true => "thread.earlier_shown",
            false => "thread.earlier_hidden",
        };
        mark(
            writing,
            envelope,
            thread_id,
            &thread.project_id,
            (thread.view_from, open),
            kind,
        )
    })
}

/// Takes the mark away: the whole thread shows again. Nothing where the view is whole.
pub fn undo_clear(
    writing: &Writing<'_>,
    envelope: &Envelope,
    thread_id: &str,
) -> Result<(), ActError> {
    let thread = standing(writing, thread_id)?;
    writing.once(envelope, Some(&thread.project_id), || {
        if thread.view_from.is_none() {
            return Ok(());
        }
        mark(
            writing,
            envelope,
            thread_id,
            &thread.project_id,
            (None, false),
            "thread.view_restored",
        )
    })
}
