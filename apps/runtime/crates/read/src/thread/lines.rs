//! A task's changes, where it holds several (packages/runtime/src/read/queries/thread.ts): each with its stack, its wait,
//! its pull request, what waits for Ship (`waitingChanges`) and its helper; and whether all of it is merged (`mergeOf`,
//! both workflow/changes/shipping.ts).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use serde_json::{Value, json};

use crate::json::{text, text_or_none};
use crate::standing::asked::Question;
use crate::standing::branches::{is_ahead_of_open, links_of, shipping};
use crate::standing::facts::Facts;

struct Line {
    id: String,
    name: Option<String>,
    branch: String,
    stacked_on: Option<String>,
    waits_for: Option<String>,
    url: Option<String>,
    helper: Option<String>,
}

/// The changes, by name; none for a task of one: one in several repositories is one change.
pub fn lines(facts: &Facts<'_>, task_id: &str) -> Result<Option<Vec<Value>>, ReadError> {
    let found = rows(
        facts.connection,
        "SELECT w.id, w.name, w.branch,
          (SELECT coalesce(o.name, o.branch) FROM folders o WHERE o.task_id = w.task_id AND o.binding_id = w.binding_id
            AND o.branch = w.toward AND o.id <> w.id LIMIT 1) AS stacked_on,
          (SELECT coalesce(o.name, o.branch) FROM folders o WHERE o.id = w.waits_for) AS waits_for,
          (SELECT c.pull_request_url FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL
            ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1) AS url,
          (SELECT h.name FROM helpers h WHERE h.task_id = w.task_id AND h.folder_id = w.id AND h.state = 'working'
            ORDER BY h.started_at LIMIT 1) AS helper
        FROM folders w
        WHERE w.task_id = ?1 AND w.access = 'write' AND w.reviewing IS NULL AND w.state IN ('ready', 'away')
        ORDER BY w.created_at, w.rowid",
        [task_id],
        |row| {
            Ok(Line {
                id: row.get(0)?,
                name: row.get(1)?,
                branch: row.get(2)?,
                stacked_on: row.get(3)?,
                waits_for: row.get(4)?,
                url: row.get(5)?,
                helper: row.get(6)?,
            })
        },
    )?;
    let names: HashSet<&str> = (found.iter())
        .map(|one| one.name.as_deref().unwrap_or(""))
        .collect();
    if names.len() <= 1 {
        return Ok(None);
    }
    let waiting = waiting(facts, task_id)?;
    let said = found.iter().map(|one| {
        json!({
            "id": one.id,
            "name": one.name.as_ref().unwrap_or(&one.branch),
            "branch": one.branch,
            "stackedOn": one.stacked_on,
            "waitsFor": one.waits_for,
            "url": one.url,
            "waiting": waiting.contains(&one.id),
            "helper": one.helper,
        })
    });
    Ok(Some(said.collect()))
}

/// The changes that wait for Ship: held, with commits in no pull request yet, or ahead of their open one.
fn waiting(facts: &Facts<'_>, task_id: &str) -> Result<HashSet<String>, ReadError> {
    let found: Vec<(String, String, Option<String>)> = rows(
        facts.connection,
        "SELECT id, path, held_at FROM folders
            WHERE task_id = ?1 AND device_id = ?2 AND access = 'write' AND reviewing IS NULL AND state = 'ready'
            ORDER BY created_at, rowid",
        (task_id, &facts.instance.device_id),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let mut unshipped = HashSet::new();
    for one in shipping(facts, task_id)? {
        let id = one.folder_id.clone();
        if facts.asked.unshipped(vec![one]).commits > 0 {
            unshipped.insert(id);
        }
    }
    let mut waiting = HashSet::new();
    for (id, path, held_at) in found {
        let waits = held_at.is_some()
            || unshipped.contains(&id)
            || {
                let open: Option<String> = first(
                facts.connection,
                "SELECT l.url FROM repository_changes c
                JOIN external_links l ON l.url = c.pull_request_url AND l.kind = 'change' AND l.listening = 1
                  AND l.task_id = (SELECT task_id FROM folders WHERE id = c.folder_id)
                WHERE c.folder_id = ?1 AND l.state = 'open' LIMIT 1",
                [&id],
                |row| row.get(0),
            )?;
                match open {
                    Some(url) => is_ahead_of_open(facts, task_id, &url, PathBuf::from(path))?,
                    None => false,
                }
            };
        if waits {
            waiting.insert(id);
        }
    }
    Ok(waiting)
}

/// Whether every repository of a task is merged: each by its latest pull request, the open one else its newest, and one
/// with none where its branch's head is in the branch it goes into, here or as its remote has it.
pub fn merged(facts: &Facts<'_>, task_id: &str) -> Result<bool, ReadError> {
    let mut latest: HashMap<String, String> = HashMap::new();
    for link in links_of(facts.connection, task_id)? {
        let state = text(&link.seen, "state");
        // One that doesn't read is no pull request to go by.
        let Some(repository) = link.seen.get("repository").and_then(Value::as_array) else {
            continue;
        };
        if state.is_empty() || text_or_none(&link.seen, "url").is_none() {
            continue;
        }
        let parts: Vec<&str> = repository.iter().filter_map(Value::as_str).collect();
        let last = latest.entry(parts.join("/").to_lowercase()).or_default();
        if last != "open" {
            state.clone_into(last);
        }
    }
    if latest.is_empty() || latest.values().any(|state| state != "merged") {
        return Ok(false);
    }
    let rest = rows(
        facts.connection,
        "SELECT w.path, l.path AS root, coalesce(w.toward, b.default_base_ref, w.base_ref) AS base
            FROM folders w
            JOIN repository_bindings b ON b.id = w.binding_id
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
            WHERE w.task_id = ?1 AND w.device_id = ?2
              -- One kept together with another, or dropped, is the task's no more; a folder only removed still is.
              AND NOT (w.state = 'cleaned' AND (SELECT e.type FROM record_events e WHERE e.aggregate_type = 'folder'
                AND e.aggregate_id = w.id ORDER BY e.sequence DESC LIMIT 1) IN ('folder.joined', 'folder.dropped'))
              AND NOT EXISTS (SELECT 1 FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL)
            ORDER BY b.created_at, b.rowid",
        (task_id, &facts.instance.device_id),
        |row| {
            Ok(Question::IsIn {
                path: row.get::<_, String>(0)?.into(),
                root: row.get::<_, String>(1)?.into(),
                branch: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
            })
        },
    )?;
    let mut all = true;
    for one in rest {
        // Each is asked, so all are answered at once.
        all &= facts.asked.is(one);
    }
    Ok(all)
}
