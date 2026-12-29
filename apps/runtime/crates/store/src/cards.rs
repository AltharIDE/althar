//! Each task's one card in its project's coordinator thread (packages/runtime/src/store/threads/cards.ts): its item holds
//! only the task's id, and what it shows is read from the task, so touching the item tells watching clients to read it
//! again.

use althar_domain::AggregateType;
use althar_record::{Change, Writing, set};

use crate::acts::ActError;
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

/// Tells watching clients the task's card and its own thread changed: what a task waits for shows in its thread too, which
/// the coordinator's card alone doesn't tell an open thread to read again (`touchTask`).
pub fn touch_task(writing: &Writing<'_>, task_id: &str) -> Result<(), ActError> {
    touch_card(writing, task_id)?;
    let task: Option<(String, i64)> = writing.read(|connection| {
        let task = "SELECT project_id, revision FROM tasks WHERE id = ?1";
        first(connection, task, [task_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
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
