//! The project's other tasks made from the same message of the person's as one (packages/runtime/src/sessions/
//! siblings.ts).

use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;

/// Another task made from the same message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sibling {
    pub task_id: String,
    pub slug: String,
    pub title: String,
    pub thread_id: String,
    pub state: String,
    /// Its lead has had its opening brief, and so needs telling of a sibling made since.
    pub heard: bool,
}

/// The project's other tasks made from the same message of the person's as this one: tasks with the same words as their
/// request, both created within one turn of the project's coordinator, however long it ran. The same words in another turn
/// are another message.
pub fn siblings_of(connection: &Connection, task_id: &str) -> Result<Vec<Sibling>, ReadError> {
    rows(
        connection,
        "SELECT o.id AS task_id, o.slug, o.title, o.state, h.id AS thread_id,
        EXISTS (SELECT 1 FROM turn_deliveries t WHERE t.thread_id = h.id) AS heard
      FROM tasks k
      JOIN tasks o ON o.project_id = k.project_id AND o.id <> k.id AND o.request = k.request
      JOIN threads h ON h.task_id = o.id AND h.kind = 'task'
      WHERE k.id = ?1 AND k.request IS NOT NULL AND EXISTS (
        -- From the coordinator's thread to its turns, by their thread: never through every turn of the project.
        SELECT 1 FROM threads c JOIN turn_deliveries d ON d.thread_id = c.id
        WHERE c.project_id = k.project_id AND c.kind = 'coordinator' AND d.requested_at <= min(k.created_at, o.created_at)
          AND coalesce(d.ended_at, '9999') >= max(k.created_at, o.created_at))
      ORDER BY o.created_at, o.rowid",
        [task_id],
        |row| {
            Ok(Sibling {
                task_id: row.get(0)?,
                slug: row.get(1)?,
                title: row.get(2)?,
                state: row.get(3)?,
                thread_id: row.get(4)?,
                heard: row.get(5)?,
            })
        },
    )
}

/// What a lead is told of the tasks made from the same message as its own; `since` it started, or at its start.
pub fn also_planned(siblings: &[Sibling], since: bool) -> String {
    let since = if since { ", since you started" } else { "" };
    let named: Vec<String> = (siblings.iter())
        .map(|task| format!("{} ({})", task.title, task.slug))
        .collect();
    format!(
        "Also planned from this message{since}, by other tasks: {}. find_tasks shows how they stand; what they cover isn't \
         yours, so don't draft an issue for it.",
        named.join("; ")
    )
}
