//! What a lead shows of its work (packages/runtime/src/store/artifacts/evidence.ts), as far as it is read here: the
//! pictures it handed, by where they are.

use std::path::Path;

use rusqlite::Connection;

use crate::reads::{ReadError, rows};

/// A picture a lead handed as evidence: its path, and the worktree it is in where that is known.
pub type Handed = (String, Option<String>);

/// The pictures a task's lead handed as evidence, or showed in its thread, by their paths in their worktrees
/// (`evidencePaths`): not committed, they are left out of what the task changed and of what it left uncommitted. Each kind
/// by its own index (thread_items_gallery_reports, thread_items_pictures).
pub fn handed_pictures(connection: &Connection, task_id: &str) -> Result<Vec<Handed>, ReadError> {
    let found: Vec<(Option<String>, Option<String>)> = rows(
        connection,
        "SELECT DISTINCT json_extract(e.value, '$.path') AS path, json_extract(e.value, '$.worktree') AS worktree
      FROM (
        SELECT i.content, '$.evidence' AS at FROM threads t JOIN thread_items i ON i.thread_id = t.id AND i.kind = 'step_result'
        WHERE t.task_id = ?1 AND t.kind = 'task'
        UNION ALL
        SELECT i.content, '$.pictures' FROM threads t JOIN thread_items i ON i.thread_id = t.id AND i.kind = 'pictures'
        WHERE t.task_id = ?1 AND t.kind = 'task'
      ) handed, json_each(handed.content, handed.at) e",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let named = found
        .into_iter()
        .filter_map(|(path, worktree)| Some((path?, worktree)));
    Ok(named.collect())
}

/// Whether a file, by its path in a worktree, is one of the pictures handed.
pub fn handed_as(pictures: &[Handed], worktree: &Path, file: &str) -> bool {
    pictures
        .iter()
        .any(|(path, of)| path == file && of.as_deref().is_none_or(|of| Path::new(of) == worktree))
}
