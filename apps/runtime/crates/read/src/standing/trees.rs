//! A task's worktrees as what git says of them for its card is asked (`worktreesOf`, packages/runtime/src/read/queries/
//! worktrees.ts), and the pictures its lead handed, which are no part of what it changed (`evidencePaths`,
//! packages/runtime/src/store/artifacts/evidence.ts).

use std::path::PathBuf;

use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use rusqlite::Connection;

use super::facts::Facts;
use super::on_git::{AskedOfTrees, Handed, OnTrees, Tree};

/// The pictures a task's lead handed as evidence, or showed in its thread: each kind by its own index
/// (thread_items_gallery_reports, thread_items_pictures).
pub fn pictures(connection: &Connection, task_id: &str) -> Result<Vec<Handed>, ReadError> {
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

/// What git says of a task's worktrees (`gitOf`): what it changed, where `changed`, and what merges here, where `here`.
pub fn on_git(
    facts: &Facts<'_>,
    task_id: &str,
    changed: bool,
    here: bool,
) -> Result<OnTrees, ReadError> {
    let trees = rows(
        facts.connection,
        "SELECT b.slug, b.display_name AS name, coalesce(w.toward, b.default_base_ref, w.base_ref) AS default_branch, b.change_target, w.path, w.branch, w.base_ref, w.base_commit,
          w.branched_at IS NOT NULL AS branched, l.path AS root, w.id AS folder_id, w.state,
          EXISTS (SELECT 1 FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL) AS opened
        FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
        LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
        WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' ORDER BY b.created_at, b.rowid",
        (task_id, &facts.instance.device_id),
        |row| {
            Ok(Tree {
                slug: row.get(0)?,
                name: row.get(1)?,
                default_branch: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                change_target: row
                    .get::<_, Option<String>>(3)?
                    .and_then(|target| target.parse().ok()),
                path: row.get::<_, String>(4)?.into(),
                branch: row.get(5)?,
                base_ref: row.get(6)?,
                base_commit: row.get(7)?,
                branched: row.get(8)?,
                root: row.get::<_, Option<String>>(9)?.map(PathBuf::from),
                folder_id: row.get(10)?,
                state: row.get(11)?,
                opened: row.get(12)?,
            })
        },
    )?;
    if !trees.iter().any(|tree| tree.branched) {
        return Ok(OnTrees::default());
    }
    let pictures = if changed {
        pictures(facts.connection, task_id)?
    } else {
        Vec::new()
    };
    Ok(facts.asked.trees(AskedOfTrees {
        trees,
        pictures,
        changed,
        here,
    }))
}
