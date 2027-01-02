//! A task's worktrees here, one per repository it changes, the project's first first (`worktreesOf`,
//! packages/runtime/src/workflow/runs/runShipping.ts), as what its lead hands and says is of them.

use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;

/// One of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tree {
    pub id: String,
    pub path: String,
    /// Its repository, as its project names it, and as a description names it.
    pub name: String,
    pub slug: String,
    /// Where its work started.
    pub base: Option<String>,
    pub branch: String,
    /// The change it is of, where its task has several.
    pub change: Option<String>,
}

/// Each change's own: a change whose folder another took (away) has none, and a pull request the task reviews isn't its work.
pub(crate) fn worktrees_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Tree>, ReadError> {
    rows(
        connection,
        "SELECT w.id, w.path, b.display_name AS name, b.slug, coalesce(w.base_commit, w.base_ref) AS base, w.branch, w.name
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.state <> 'away' AND w.reviewing IS NULL
            ORDER BY b.created_at, b.rowid, w.created_at, w.rowid",
        [task_id, device_id],
        |row| {
            Ok(Tree {
                id: row.get(0)?,
                path: row.get(1)?,
                name: row.get(2)?,
                slug: row.get(3)?,
                base: row.get(4)?,
                branch: row.get(5)?,
                change: row.get(6)?,
            })
        },
    )
}
