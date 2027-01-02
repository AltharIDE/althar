//! A task's title written, with who wrote it (packages/runtime/src/store/threads/taskTitle.ts).

use althar_domain::AggregateType;
use althar_kit::errors::{ErrorCode, TaskRefusal};
use althar_kit::js;
use althar_record::{Envelope, Fact, Writing, fields, set};

use crate::acts::ActError;
use crate::cards::touch_card;
use crate::reads::first;
use crate::search_rows::index_task;

/// How long a task's title may be: it is read in a line, beside other things, on every screen.
pub const TITLE_LENGTH: usize = 60;

/// Writes a task's title: whether it is another (`retitleTask`).
pub fn retitle_task(
    writing: &Writing<'_>,
    envelope: &Envelope,
    task_id: &str,
    title: &str,
) -> Result<bool, ActError> {
    let title = js::trim(title);
    let refused = |why| ActError::from(ErrorCode::TaskRefused { why });
    if title.is_empty() {
        return Err(refused(TaskRefusal::NoTitle));
    }
    if js::length(title) > TITLE_LENGTH {
        return Err(refused(TaskRefusal::TitleTooLong));
    }
    let (project_id, was): (String, String) = writing.read(|connection| {
        first(
            connection,
            "SELECT project_id, title FROM tasks WHERE id = ?1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?
        .ok_or_else(|| ActError::not_found("task", task_id))
    })?;
    if was == title {
        return Ok(false);
    }
    let revision = writing.change(task_id, &set!("tasks"; "title" => title.to_owned()))?;
    writing.record(&Fact {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind: "task.renamed",
        payload: fields! { "title" => title, "was" => was },
        actor_id: &envelope.actor_id,
        command_id: Some(&envelope.command_id),
    })?;
    index_task(writing, task_id)?;
    touch_card(writing, task_id)?;
    Ok(true)
}
