//! A task's worktrees as what git says of them for its card is asked (`worktreesOf`, packages/runtime/src/read/queries/
//! worktrees.ts).

use std::path::PathBuf;

use althar_rt_store::ReadError;
use althar_rt_store::evidence::handed_pictures;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::tools::moves::tool_call_moves;

use super::facts::Facts;
use super::keeping::Owner;
use super::on_git::{AskedOfTrees, OnTrees, Tree};

/// What is asked of git of a task's worktrees: what it changed, and what merges here; `fresh`, the files it changed are read
/// again whatever is kept, for the person looking at them.
#[derive(Clone, Copy, Default)]
pub struct Wants {
    pub changed: bool,
    pub here: bool,
    pub fresh: bool,
}

/// What git says of a task's worktrees (`gitOf`).
pub fn on_git(
    facts: &Facts<'_>,
    task_id: &str,
    Wants {
        changed,
        here,
        fresh,
    }: Wants,
) -> Result<OnTrees, ReadError> {
    let trees = rows(
        facts.connection,
        "SELECT b.slug, b.display_name AS name, coalesce(w.toward, b.default_base_ref, w.base_ref) AS default_branch, b.change_target, w.path, w.branch, w.base_ref, w.base_commit,
          w.branched_at IS NOT NULL AS branched, l.path AS root, w.id AS folder_id, w.state,
          EXISTS (SELECT 1 FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL) AS opened, w.project_id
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
                owner: Owner {
                    task_id: task_id.to_owned(),
                    project_id: row.get(13)?,
                },
            })
        },
    )?;
    if !trees.iter().any(|tree| tree.branched) {
        return Ok(OnTrees::default());
    }
    let pictures = if changed {
        handed_pictures(facts.connection, task_id)?
    } else {
        Vec::new()
    };
    let calls = if changed {
        calls_of(facts, task_id)?
    } else {
        String::new()
    };
    Ok(facts.asked.trees(AskedOfTrees {
        trees,
        pictures,
        calls,
        fresh,
        changed,
        here,
    }))
}

/// The lead's tool calls, how many and how often one started or changed status: how its edits that nobody staged show, once
/// any call starts or ends, however old. Not as a call goes on, which moves its item with every word of its progress and
/// would read git again each time; nor by reading every call's status, thousands in a long one.
fn calls_of(facts: &Facts<'_>, task_id: &str) -> Result<String, ReadError> {
    let counted: Option<(String, i64)> = first(
        facts.connection,
        "SELECT t.id AS thread_id, (SELECT count(*) FROM thread_items i WHERE i.thread_id = t.id AND i.kind = 'tool_call') AS count
            FROM threads t WHERE t.task_id = ?1 AND t.kind = 'task'",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(counted.map_or_else(String::new, |(thread_id, count)| {
        format!("{count}:{}", tool_call_moves(&thread_id))
    }))
}
