//! A project's tasks as a list names them (packages/runtime/src/read/queries/tasks.ts).

use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_wire::generated::{TaskList, TaskSummary};
use rusqlite::Connection;

use crate::{Reading, feed};

/// `tasks`: a project's, the latest made first.
pub fn tasks(
    connection: &Connection,
    reading: &Reading,
    project_id: &str,
) -> Result<TaskList, ReadError> {
    Ok(TaskList {
        cursor: feed::cursor(connection)?,
        tasks: rows(
            connection,
            include_str!("sql/tasks.sql"),
            (&reading.instance.device_id, project_id),
            |row| {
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
            },
        )?,
        extra: Default::default(),
    })
}
