//! What a project's chat shows (packages/runtime/src/store/threads/chatView.ts; docs/decisions/101): clearing the view marks
//! the coordinator's thread where the cleared view begins. Its items stay, and what is still open is carried in. Show
//! earlier opens what came before the mark, and Undo takes the mark away. The mark is the thread's, so every window agrees.
//! Forgetting the conversation deletes its items, but for what is still open, once no session is on the thread.

use althar_domain::AggregateType;
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::{Envelope, Fact, Writing, fields, set, sql};

use crate::acts::ActError;
use crate::content;
use crate::items::{At, add_item};
use crate::reads::{ReadError, first, rows};
use rusqlite::Connection;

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

/// SQL over a thread item `i` and its input `u`: what a person reads in the thread as the conversation (`CONVERSATION`).
macro_rules! conversation {
    () => {
        concat!(
            "(u.state IS NULL OR u.state <> 'withdrawn') AND NOT ",
            open_item!(),
            " AND NOT ",
            fresh_line!()
        )
    };
}

/// What the thread says once its conversation is forgotten (`FRESH_SESSION`), as `fresh_line` finds it.
const FRESH_SESSION: &str = "Fresh session";

/// The SQL over a thread's item `i` that says it is still open, for the page that carries such items into a cleared view.
pub const OPEN_ITEM: &str = open_item!();

/// A coordinator's thread: whose it is, where its cleared view begins, and whether what came before that is open.
struct Thread {
    project_id: String,
    view_from: Option<i64>,
    earlier_shown: bool,
    revision: i64,
}

/// The coordinator thread's own row; anything else is not a thread whose chat is cleared.
fn standing(connection: &Connection, thread_id: &str) -> Result<Thread, ReadError> {
    first(
        connection,
        "SELECT project_id, view_from, earlier_shown, revision FROM threads WHERE id = ?1 AND kind = 'coordinator'",
        [thread_id],
        |row| {
            Ok(Thread {
                project_id: row.get(0)?,
                view_from: row.get(1)?,
                earlier_shown: row.get(2)?,
                revision: row.get(3)?,
            })
        },
    )?
    .ok_or_else(|| ReadError::not_found("coordinator thread", thread_id))
}

/// How a coordinator's thread is read: whether its view is cleared, and what there is to clear and to forget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    /// The sequence where the cleared view begins; none while the view is whole.
    pub from: Option<i64>,
    /// What came before it is open in its place.
    pub earlier_shown: bool,
    /// Something in the view is conversation, and something of the whole thread is.
    pub clearable: bool,
    pub forgettable: bool,
    /// It moves with each change to it.
    pub version: i64,
}

/// How a coordinator's thread is read now.
pub fn view(connection: &Connection, thread_id: &str) -> Result<View, ReadError> {
    let thread = standing(connection, thread_id)?;
    let seen = first(
        connection,
        concat!(
            "SELECT
        EXISTS (SELECT 1 FROM thread_items i LEFT JOIN user_inputs u ON u.id = i.user_input_id
          WHERE i.thread_id = ?1 AND i.sequence >= ?2 AND ",
            conversation!(),
            "),
        EXISTS (SELECT 1 FROM thread_items i LEFT JOIN user_inputs u ON u.id = i.user_input_id
          WHERE i.thread_id = ?1 AND ",
            conversation!(),
            ")"
        ),
        (thread_id, thread.view_from.unwrap_or(1)),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let (clearable, forgettable) = seen.unwrap_or_default();
    Ok(View {
        from: thread.view_from,
        earlier_shown: thread.view_from.is_some() && thread.earlier_shown,
        clearable,
        forgettable,
        version: thread.revision,
    })
}

fn standing_now(writing: &Writing<'_>, thread_id: &str) -> Result<Thread, ActError> {
    writing.read(|connection| standing(connection, thread_id).map_err(ActError::from))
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
    let thread = standing_now(writing, thread_id)?;
    writing.once(envelope, Some(&thread.project_id), || {
        let (clearable, next) = writing.read::<_, ActError>(|connection| {
            let next =
                "SELECT coalesce(max(sequence), 0) + 1 FROM thread_items WHERE thread_id = ?1";
            let next: Option<i64> = first(connection, next, [thread_id], |row| row.get(0))?;
            Ok((view(connection, thread_id)?.clearable, next.unwrap_or(1)))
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
    let thread = standing_now(writing, thread_id)?;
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
    let thread = standing_now(writing, thread_id)?;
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

/// Whether this command has forgotten a conversation already, so what was said since is left alone. Not found for a thread
/// that isn't a coordinator's, as only a project's coordinator forgets: a task's lead is stopped by Stop.
pub fn has_forgotten(
    writing: &Writing<'_>,
    envelope: &Envelope,
    thread_id: &str,
) -> Result<bool, ActError> {
    standing_now(writing, thread_id)?;
    writing.read(|connection| {
        let receipt = "SELECT 1 FROM command_receipts WHERE actor_id = ?1 AND command_id = ?2";
        let by = [&envelope.actor_id, &envelope.command_id];
        let found: Option<i64> = first(connection, receipt, by, |row| row.get(0))?;
        Ok(found.is_some())
    })
}

/// Where a conversation stood as the person asked to forget it: what is said after that begins the next one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forgetting {
    /// The thread's last message then, and its last item.
    last_input: i64,
    last_item: i64,
    /// What was open then, which stays though it is settled meanwhile, as its answer may wait for the next session.
    open: Vec<String>,
}

/// Where a coordinator's conversation stands now, for [`forget`] to go no further.
pub fn forgetting_now(connection: &Connection, thread_id: &str) -> Result<Forgetting, ReadError> {
    standing(connection, thread_id)?;
    let last = first(
        connection,
        "SELECT (SELECT coalesce(max(sequence), 0) FROM user_inputs WHERE thread_id = ?1),
          (SELECT coalesce(max(sequence), 0) FROM thread_items WHERE thread_id = ?1)",
        [thread_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let open = concat!(
        "SELECT i.id FROM thread_items i WHERE i.thread_id = ?1 AND ",
        open_item!()
    );
    let (last_input, last_item) = last.unwrap_or_default();
    Ok(Forgetting {
        last_input,
        last_item,
        open: rows(connection, open, [thread_id], |row| row.get(0))?,
    })
}

/// Forgets the conversation: its items go, but for what is still open, and so does the mark; what waits in the queue is
/// withdrawn. The thread then says where the fresh session begins. Run once no session is on the thread, or the session's own
/// writes would follow it. What was said and happened since it was `asked` stays, but for what that session left. `ended` is
/// the session that ended for it, if any: a fresh one is told of though no item went.
pub fn forget(
    writing: &Writing<'_>,
    envelope: &Envelope,
    thread_id: &str,
    asked: &Forgetting,
    ended: Option<&str>,
) -> Result<(), ActError> {
    let thread = standing_now(writing, thread_id)?;
    let project_id = thread.project_id.as_str();
    writing.once(envelope, Some(project_id), || {
        // Read before the queue is withdrawn, which takes its messages out of what the thread shows.
        let (said, waiting) = writing.read::<_, ActError>(|connection| {
            let said = view(connection, thread_id)?.forgettable;
            let waiting = "SELECT id FROM user_inputs WHERE thread_id = ?1 AND state = 'queued' AND sequence <= ?2";
            let to = (thread_id, asked.last_input);
            let waiting: Vec<String> = rows(connection, waiting, to, |row| row.get(0))?;
            Ok((said, waiting))
        })?;
        // What waits in the queue is never read: not by this session, and not by the one that starts next.
        for input_id in &waiting {
            let withdrawn = set!("user_inputs"; "state" => "withdrawn".to_owned());
            let revision = writing.change(input_id, &withdrawn)?;
            writing.record(&Fact {
                project_id: Some(project_id),
                aggregate_type: AggregateType::UserInput,
                aggregate_id: input_id,
                revision,
                kind: "user_input.withdrawn",
                payload: fields! {},
                actor_id: &envelope.actor_id,
                command_id: Some(&envelope.command_id),
            })?;
        }
        // With nothing said and no session, there is nothing to forget, and no fresh session to tell of.
        if said || ended.is_some() {
            let open = Json::from(asked.open.clone()).text();
            // A message is as old as it was said, wherever in the thread it stands now.
            writing.run(
                sql!(concat!(
                    "DELETE FROM thread_items WHERE thread_id = ?1 AND id NOT IN (
                  SELECT i.id FROM thread_items i WHERE i.thread_id = ?1 AND ",
                    open_item!(),
                    ") AND id NOT IN (SELECT value FROM json_each(?2))
                    AND CASE WHEN user_input_id IS NULL THEN sequence <= ?3 OR provider_session_id = ?5
                      ELSE (SELECT u.sequence FROM user_inputs u WHERE u.id = user_input_id) <= ?4 END"
                )),
                (thread_id, open, asked.last_item, asked.last_input, ended),
            )?;
            let fresh = content! { Notice;
                "source" => "runtime", "severity" => "info", "title" => FRESH_SESSION, "description" => Json::Null,
            };
            add_item(writing, &At::of(project_id, thread_id), &fresh)?;
        }
        let kind = "thread.conversation_forgotten";
        mark(writing, envelope, thread_id, project_id, (None, false), kind)
    })
}
