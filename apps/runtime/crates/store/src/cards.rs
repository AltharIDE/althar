//! Each task's one card in its project's coordinator thread (packages/runtime/src/store/threads/cards.ts): its item holds
//! only the task's id, and what it shows is read from the task, so touching the item tells watching clients to read it
//! again.

use althar_domain::AggregateType;
use althar_record::ledger::Table;
use althar_record::{Change, Fact, Writing, fields, set};

use crate::acts::ActError;
use crate::content;
use crate::instance::Instance;
use crate::items::{At, add_item, add_note};
use crate::reads::first;

/// Tells watching clients the task's card changed, where it has one, so they read it again.
pub fn touch_card(writing: &Writing<'_>, task_id: &str) -> Result<(), ActError> {
    let card: Option<(String, String, String)> = writing.read(|connection| {
        first(
            connection,
            "SELECT i.id, i.project_id, i.content FROM thread_items i JOIN threads t ON t.id = i.thread_id
      WHERE t.kind = 'coordinator' AND i.kind = 'task' AND i.subject_id = ?1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(ActError::from)
    })?;
    let Some((id, project_id, content)) = card else {
        return Ok(());
    };
    // The item itself doesn't change; its revision moves on, so the feed says it did.
    let revision = writing.change(&id, &set!("thread_items"; "content" => content))?;
    writing.notify(&Change {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::ThreadItem,
        aggregate_id: &id,
        revision,
    })?;
    Ok(())
}

/// Tells watching clients to read a project again, its coordinator's screen with it, though nothing of its record changed.
pub fn touch_project(writing: &Writing<'_>, project_id: &str) -> Result<(), ActError> {
    let before: Option<i64> = writing.read::<_, ActError>(|connection| {
        let sql = "SELECT revision FROM projects WHERE id = ?1";
        Ok(first(connection, sql, [project_id], |row| row.get(0))?)
    })?;
    let Some(before) = before else {
        return Ok(());
    };
    let revision = writing.bump(Table::Projects, project_id, before)?;
    writing.notify(&Change {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Project,
        aggregate_id: project_id,
        revision,
    })?;
    Ok(())
}

/// A project's coordinator thread.
fn coordinator_of(writing: &Writing<'_>, project_id: &str) -> Result<Option<String>, ActError> {
    writing.read(|connection| {
        first(
            connection,
            "SELECT id FROM threads WHERE project_id = ?1 AND kind = 'coordinator' LIMIT 1",
            [project_id],
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })
}

/// Posts the task's card in its project's coordinator thread, unless it is there already.
pub fn post_card(writing: &Writing<'_>, project_id: &str, task_id: &str) -> Result<(), ActError> {
    let there: Option<i64> = writing.read(|connection| {
        first(
            connection,
            "SELECT 1 FROM thread_items i JOIN threads t ON t.id = i.thread_id
      WHERE t.kind = 'coordinator' AND i.kind = 'task' AND i.subject_id = ?1",
            [task_id],
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    if there.is_some() {
        return touch_card(writing, task_id);
    }
    if let Some(thread_id) = coordinator_of(writing, project_id)? {
        let place = At::of(project_id, &thread_id);
        add_item(writing, &place, &content!(Task; "taskId" => task_id))?;
    }
    Ok(())
}

/// Tells watching clients the task changed, and its card with it, though no row of its own did.
pub fn touch_task(writing: &Writing<'_>, task_id: &str) -> Result<(), ActError> {
    touch_card(writing, task_id)?;
    let task: Option<(String, i64)> = writing.read(|connection| {
        first(
            connection,
            "SELECT project_id, revision FROM tasks WHERE id = ?1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(ActError::from)
    })?;
    if let Some((project_id, revision)) = task {
        writing.notify(&Change {
            project_id: Some(&project_id),
            aggregate_type: AggregateType::Task,
            aggregate_id: task_id,
            revision,
        })?;
    }
    Ok(())
}

/// A chat that left Scratch for the board, said in one line in the coordinator's conversation, where its asides sit: so
/// the conversation keeps a record of it, as of a task it started.
pub fn left_asides(writing: &Writing<'_>, project_id: &str, task_id: &str) -> Result<(), ActError> {
    let title: Option<String> = writing.read(|connection| {
        first(
            connection,
            "SELECT title FROM tasks WHERE id = ?1",
            [task_id],
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    if let (Some(thread_id), Some(title)) = (coordinator_of(writing, project_id)?, title) {
        let place = At::of(project_id, &thread_id);
        add_note(
            writing,
            &place,
            &format!("An aside became a task: {title}"),
            None,
        )?;
    }
    Ok(())
}

/// A chat on Scratch that may leave it: its project and thread, and what it took since it was put there.
struct Chat {
    project_id: String,
    thread_id: Option<String>,
    branched: bool,
    linked: bool,
    drafted: bool,
}

/// A chat on Scratch moves to the board as soon as it takes a worktree or an output (a task is a conversation plus parts,
/// "Asides"), looked at where one can take them: a branch of its own, a pull request, or a review it drafted, since it was
/// put there; said in its thread. Nothing moves back to Scratch by itself, and one the person put back stays until it takes
/// something new.
pub fn off_scratch(
    writing: &Writing<'_>,
    instance: &Instance,
    task_id: &str,
) -> Result<(), ActError> {
    let chat = writing.read(|connection| {
        // Most tasks are on the board: one look at the task's own row, before anything that reads more. An artifact's own
        // chat is never a task on the board, whatever it writes (ADR-104, "Talking to an artifact"); nor is a chat with no
        // project, in this computer's place, which has no board.
        let waits: Option<i64> = first(
            connection,
            "SELECT 1 FROM tasks k JOIN projects p ON p.id = k.project_id
      WHERE k.id = ?1 AND k.shelf = 'scratch' AND k.artifact_chat <> 1 AND p.kind <> 'computer'",
            [task_id],
            |row| row.get(0),
        )?;
        if waits.is_none() {
            return Ok::<_, ActError>(None);
        }
        let chat = first(
            connection,
            "WITH shelved AS (
        SELECT coalesce(max(e.occurred_at), '') AS at FROM record_events e
        WHERE e.aggregate_type = 'task' AND e.aggregate_id = ?1 AND e.type = 'task.shelved')
      SELECT k.project_id, (SELECT t.id FROM threads t WHERE t.task_id = k.id AND t.kind = 'task') AS thread_id,
        EXISTS (SELECT 1 FROM folders w WHERE w.task_id = k.id AND w.access = 'write' AND w.branched_at > shelved.at) AS branched,
        EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind IN ('change', 'review') AND l.created_at > shelved.at) AS linked,
        EXISTS (SELECT 1 FROM review_drafts d WHERE d.task_id = k.id AND d.created_at > shelved.at) AS drafted
      FROM tasks k, shelved WHERE k.id = ?1 AND k.shelf = 'scratch'",
            [task_id],
            |row| {
                Ok(Chat {
                    project_id: row.get(0)?,
                    thread_id: row.get(1)?,
                    branched: row.get(2)?,
                    linked: row.get(3)?,
                    drafted: row.get(4)?,
                })
            },
        )?;
        Ok(chat.filter(|chat| chat.branched || chat.linked || chat.drafted))
    })?;
    let Some(chat) = chat else {
        return Ok(());
    };
    // Recorded as the person's move is (`shelve`), by Althar: the record and every window hear it left.
    let revision = writing.change(task_id, &set!("tasks"; "shelf" => None::<String>))?;
    writing.record(&Fact {
        project_id: Some(&chat.project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind: "task.shelved",
        payload: fields! { "shelf" => None::<String> },
        actor_id: &instance.system_id,
        command_id: None,
    })?;
    left_asides(writing, &chat.project_id, task_id)?;
    if let Some(thread_id) = &chat.thread_id {
        let title = if chat.branched {
            "On the board now: it took a worktree."
        } else if chat.drafted {
            "On the board now: it drafted a review."
        } else {
            "On the board now: it has a pull request."
        };
        let place = At::of(&chat.project_id, thread_id);
        add_note(writing, &place, title, Some("aside"))?;
    }
    // Its card is worked out again, as when the person moves it (`shelve`): off Scratch, it waits on its board like any task.
    touch_task(writing, task_id)
}
