//! A reply the person hasn't seen (packages/runtime/src/workflow/tasks/replied.ts): when the task's lead last answered,
//! in a turn the person's words began after its plan or one after it, since they last had the task open, in a turn begun
//! since it last settled. Read by the card, which waits in Needs you for it, and as the person opens the task. It is here,
//! below both, where the TypeScript's reads reach up to its workflow for it.

use rusqlite::Connection;

use crate::reads::{ReadError, first};

/// When it was, where there is one.
pub fn replied_at(connection: &Connection, task_id: &str) -> Result<Option<String>, ReadError> {
    let at: Option<Option<String>> = first(
        connection,
        "SELECT max(d.ended_at) AS at FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id JOIN tasks k ON k.id = t.task_id
      WHERE t.task_id = ?1 AND t.kind = 'task' AND d.state = 'completed' AND d.ended_at > coalesce(k.seen_at, '')
        AND d.delivered_at > coalesce(k.settled_at, '')
        AND d.delivered_at >= (SELECT max(p.delivered_at) FROM turn_deliveries p WHERE p.thread_id = t.id AND p.heads IS NOT NULL)
        AND EXISTS (SELECT 1 FROM thread_items i WHERE i.delivery_id = d.id AND i.kind = 'agent_message')",
        [task_id],
        |row| row.get(0),
    )?;
    Ok(at.flatten())
}
