//! A project's tasks as a list names them (packages/runtime/src/read/queries/tasks.ts).

use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_wire::generated::{TaskList, TaskSummary};
use rusqlite::Connection;

use crate::{Reading, feed};

/// A list's rows, as one of a project's or a task's own asks for them.
macro_rules! select {
    ($which:literal) => {
        concat!(include_str!("sql/tasks.sql"), $which)
    };
}

fn summaries(
    connection: &Connection,
    reading: &Reading,
    select: &str,
    of: &str,
) -> Result<Vec<TaskSummary>, ReadError> {
    let device_id = &reading.instance.device_id;
    rows(connection, select, (device_id, of), |row| {
        Ok(TaskSummary {
            id: row.get(0)?,
            project_id: row.get(1)?,
            title: row.get(2)?,
            slug: row.get(3)?,
            thread_id: row.get(4)?,
            state: row.get(5)?,
            branch: row.get(6)?,
            agent_id: row.get(7)?,
            waiting: (row.get::<_, i64>(8)? as f64).into(),
            created_at: row.get(9)?,
            extra: Default::default(),
        })
    })
}

/// `tasks`: a project's, the latest made first.
pub fn tasks(
    connection: &Connection,
    reading: &Reading,
    project_id: &str,
) -> Result<TaskList, ReadError> {
    let of_project = select!("WHERE k.project_id = ?2 ORDER BY k.created_at DESC, k.id DESC");
    Ok(TaskList {
        cursor: feed::cursor(connection)?,
        tasks: summaries(connection, reading, of_project, project_id)?,
        extra: Default::default(),
    })
}

/// `task`: one, as a list names it.
pub fn task(
    connection: &Connection,
    reading: &Reading,
    task_id: &str,
) -> Result<TaskSummary, ReadError> {
    let found = summaries(connection, reading, select!("WHERE k.id = ?2"), task_id)?;
    let found = found.into_iter().next();
    found.ok_or_else(|| ReadError::not_found("task", task_id))
}
