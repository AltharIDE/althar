//! Asides (packages/runtime/src/workspace/tasks/scratch.ts): a chat on Scratch, with a copy of the default branch and
//! nothing installed in it. Here is where an install or a run stands for one, and how one it makes a task becomes it.

use althar_domain::AggregateType;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::cards::{left_asides, touch_task};
use althar_rt_store::items::{At, add_note};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, ReadError};
use rusqlite::Connection;

use crate::task_kinds::started_at_once_in;

/// Where an install, a build or a run stands for a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildsAs {
    /// On the board, as any.
    Task,
    /// An aside the coordinator started with start_task, which such work makes a task ([`become_task`]).
    Becomes,
    /// Any other on Scratch, and a chat with no project, which has no board to become a task on.
    Never,
}

/// Where an install, a build or a run stands for a task (`buildsAs`).
pub fn builds_as(connection: &Connection, task_id: &str) -> Result<BuildsAs, ReadError> {
    let becomes: Option<bool> = first(
        connection,
        &format!(
            "SELECT p.kind = 'repository' AND {} FROM tasks k JOIN projects p ON p.id = k.project_id
            WHERE k.id = ?1 AND k.shelf = 'scratch'",
            started_at_once_in("k")
        ),
        [task_id],
        |row| row.get(0),
    )?;
    Ok(match becomes {
        None => BuildsAs::Task,
        Some(true) => BuildsAs::Becomes,
        Some(false) => BuildsAs::Never,
    })
}

/// An aside started with start_task whose own copy is about to be installed or run: a task from here, said in its thread.
/// Nothing for any other.
pub fn become_task(
    writing: &Writing<'_>,
    instance: &Instance,
    task_id: &str,
) -> Result<(), ActError> {
    let (stands, project, thread) = writing.read::<_, ActError>(|connection| {
        let project = "SELECT project_id FROM tasks WHERE id = ?1";
        let project: Option<String> = first(connection, project, [task_id], |row| row.get(0))?;
        let thread = "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'";
        let thread: Option<String> = first(connection, thread, [task_id], |row| row.get(0))?;
        Ok((builds_as(connection, task_id)?, project, thread))
    })?;
    let (BuildsAs::Becomes, Some(project)) = (stands, project) else {
        return Ok(());
    };
    let revision = writing.change(task_id, &set!("tasks"; "shelf" => None::<String>))?;
    writing.record(&Fact {
        project_id: Some(&project),
        aggregate_type: AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind: "task.shelved",
        payload: fields! { "shelf" => None::<String> },
        actor_id: &instance.system_id,
        command_id: None,
    })?;
    left_asides(writing, &project, task_id)?;
    touch_task(writing, task_id)?;
    if let Some(thread) = thread {
        let title = "On the board now: it needs the project installed.";
        add_note(writing, &At::of(&project, &thread), title, Some("aside"))?;
    }
    Ok(())
}
