//! What a plan's card says of where it would work, while it can change: who works in its checkouts now (`localTakenFor`,
//! packages/runtime/src/workspace/worktrees/local.ts), and the branches it can work toward (`planTowardChoices`,
//! packages/runtime/src/workspace/projects/towards.ts).

use std::collections::HashSet;
use std::path::PathBuf;

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use serde_json::{Map, Value, json};

use super::asked::Repository;
use super::facts::Facts;

/// The task that works in one of a task's repositories' own checkouts now, from any project; null where none does.
pub fn taken_by(facts: &Facts<'_>, task_id: &str) -> Result<Value, ReadError> {
    let device = &facts.instance.device_id;
    let own: Vec<String> = rows(
        facts.connection,
        "SELECT l.path FROM folders w JOIN repository_locations l ON l.binding_id = w.binding_id AND l.device_id = w.device_id
      WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write'",
        (task_id, device),
        |row| row.get(0),
    )?;
    if own.is_empty() {
        return Ok(Value::Null);
    }
    // Taken and not given back, by tasks settled or not, a removed project's too, oldest first.
    let holding: Vec<(String, String, String)> = rows(
        facts.connection,
        "SELECT k.id, k.title, l.path FROM folders w
      JOIN repository_locations l ON l.binding_id = w.binding_id AND l.device_id = w.device_id
      JOIN tasks k ON k.id = w.task_id
      WHERE w.device_id = ?2 AND w.made_by IS NULL AND w.kind = 'checkout' AND w.state = 'ready' AND w.returned_at IS NULL
        AND w.task_id <> ?1
      ORDER BY w.created_at, w.rowid",
        (task_id, device),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    if holding.is_empty() {
        return Ok(Value::Null);
    }
    let key = |path: &String| facts.asked.checkout(PathBuf::from(path));
    let own: HashSet<String> = own.iter().map(key).collect();
    let holder = (holding.iter()).find(|(_, _, path)| own.contains(&key(path)));
    Ok(holder.map_or(
        Value::Null,
        |(id, title, _)| json!({ "taskId": id, "title": title }),
    ))
}

/// What the card offers to work toward: its first repository's default branch, the branch it works toward where that isn't
/// it, the remote's branches, and, for a plan only proposed, the repository a branch typed in the list is made in. Nothing
/// for a task with no repository here.
pub fn toward_choices(
    facts: &Facts<'_>,
    task_id: &str,
    proposed: bool,
) -> Result<Map<String, Value>, ReadError> {
    let mut said = Map::new();
    let spot = first(
        facts.connection,
        "SELECT w.toward, w.binding_id, l.path, b.default_base_ref, b.change_target FROM folders w
      JOIN repository_bindings b ON b.id = w.binding_id
      JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = w.device_id
      WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' ORDER BY b.created_at, b.rowid",
        (task_id, &facts.instance.device_id),
        |row| {
            let target: Option<String> = row.get(4)?;
            let repository = Repository {
                root: row.get::<_, String>(2)?.into(),
                base: row.get(3)?,
                upstream: matches!(target.as_deref(), Some("upstream" | "upstream_branch")),
            };
            Ok((row.get::<_, Option<String>>(0)?, row.get::<_, String>(1)?, repository))
        },
    )?;
    let Some((toward, binding_id, repository)) = spot else {
        return Ok(said);
    };
    let (default_branch, branches) = facts.asked.toward(repository);
    said.insert("toward".to_owned(), toward.into());
    said.insert("defaultBranch".to_owned(), default_branch.into());
    said.insert("branches".to_owned(), branches.into());
    if proposed {
        said.insert("repositoryId".to_owned(), binding_id.into());
    }
    Ok(said)
}
