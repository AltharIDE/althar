//! What runs in a project, or in a task's worktrees (`runnables`, packages/runtime/src/workspace/launches/launches.ts): each
//! as kept, with the command it runs now, its repository's own way worked out from what is in its folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::standing::facts::Facts;

struct Kept {
    id: String,
    name: Option<String>,
    command: Option<String>,
    /// Its repository here: its name, its folder, the folder in it the project is about, and the command kept for it.
    repository: String,
    root: PathBuf,
    within: Option<String>,
    run_command: Option<String>,
    /// Who kept it: the person, or an agent.
    actor_kind: Option<String>,
    agent_id: Option<String>,
    binding_id: String,
}

/// In the project's order; of a task's, those of the repositories it has a worktree of, never a copy it only reads.
pub fn runnables(
    facts: &Facts<'_>,
    project_id: &str,
    task_id: Option<&str>,
) -> Result<Vec<Value>, ReadError> {
    let kept = rows(
        facts.connection,
        "SELECT r.id, r.name, r.command, b.display_name, l.path, b.folder, b.run_command, a.kind, a.agent_id, b.id
            FROM runnables r
            JOIN repository_bindings b ON b.id = r.binding_id AND b.project_id = r.project_id AND b.detached_at IS NULL
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
            LEFT JOIN actors a ON a.id = r.kept_by_actor_id
            WHERE r.project_id = ?1 AND r.dropped_at IS NULL
            ORDER BY r.position, r.created_at, r.rowid",
        (project_id, &facts.instance.device_id),
        |row| {
            Ok(Kept {
                id: row.get(0)?,
                name: row.get(1)?,
                command: row.get(2)?,
                repository: row.get(3)?,
                root: row.get::<_, String>(4)?.into(),
                within: row.get(5)?,
                run_command: row.get(6)?,
                actor_kind: row.get(7)?,
                agent_id: row.get(8)?,
                binding_id: row.get(9)?,
            })
        },
    )?;
    let device_id = &facts.instance.device_id;
    let worktrees = match task_id {
        Some(task_id) => Some(worktrees(facts.connection, task_id, device_id)?),
        None => None,
    };
    let run = kept.into_iter().filter_map(|one| {
        let root = match &worktrees {
            Some(its) => its.get(&one.binding_id)?.into(),
            None => one.root.clone(),
        };
        shown(facts, one, root)
    });
    Ok(run.collect())
}

/// Where each repository runs for a task: its worktree there, the last where it has several.
fn worktrees(
    connection: &Connection,
    task_id: &str,
    device_id: &str,
) -> Result<HashMap<String, String>, ReadError> {
    let found = rows(
        connection,
        "SELECT binding_id, path FROM folders WHERE task_id = ?1 AND device_id = ?2 AND access = 'write'",
        [task_id, device_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(found.into_iter().collect())
}

/// One with the command it runs; none where its repository's own way can't be told.
fn shown(facts: &Facts<'_>, kept: Kept, root: PathBuf) -> Option<Value> {
    let own = kept.command.is_none();
    let from = match (own, kept.actor_kind.as_deref()) {
        (true, _) if kept.run_command.is_none() => "repository",
        (false, Some("person")) => "person",
        (false, _) if kept.agent_id.as_deref() == Some("coordinator") => "coordinator",
        _ => "agent",
    };
    let command = kept.command.or(kept.run_command).or_else(|| {
        // A finished task's folder that was removed says how it runs from its repository's own folder, until running brings
        // it back (ADR-056).
        (facts.asked).runs(root, kept.root, kept.within)
    })?;
    Some(json!({
        "id": kept.id,
        "name": kept.name,
        "command": command,
        "repository": kept.repository,
        "own": own,
        "from": from,
    }))
}

/// How a repository runs from `root`, or from `instead` where that isn't there, as what is in its folder says. It waits on
/// the disk.
pub fn runs(root: &Path, instead: &Path, within: Option<&str>) -> Option<String> {
    let root = if root.exists() { root } else { instead };
    let folder = match within {
        Some(within) => root.join(within),
        None => root.to_owned(),
    };
    let machine = althar_rules::system::Machine::local();
    let (folder, root) = (folder.to_string_lossy(), root.to_string_lossy());
    let run = althar_rules::reach::run_command_in(&folder, &root, machine.platform, &machine)?;
    Some(run.command)
}
