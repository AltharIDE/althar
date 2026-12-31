//! What a host reads of the store for itself, rather than a window (packages/runtime/src/read/host/hostReads.ts, workflow/
//! tasks/settled.ts): counts, ids, versions and states, and names only for the host to hide. Never what anyone wrote.

use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use regex::Regex;
use rusqlite::{Connection, Row};
use serde_json::{Value, json};

type Rows = Result<Vec<Value>, ReadError>;

/// The names a report may carry, for the host to hide (`runtimeNames`, apps/desktop/src/runtime/facts.ts, DEV-61): the
/// projects' names and slugs, and every name a repository goes by: its own, its folders', and the owners and names in its
/// remotes.
pub fn names(connection: &Connection) -> Result<Value, ReadError> {
    // The person's projects first, so each keeps its stand-in however many places for chats with no project there are.
    let projects = "SELECT name, slug FROM projects ORDER BY kind = 'computer'";
    let bindings = "SELECT slug, display_name, remote_fingerprints FROM repository_bindings";
    let locations = "SELECT path, observed_remotes FROM repository_locations";
    let folders = "SELECT path FROM project_folders";
    let pair = |row: &Row<'_>| Ok([row.get(0)?, row.get(1)?]);
    let projects: Vec<[String; 2]> = rows(connection, projects, [], pair)?;
    let bindings: Vec<([String; 2], String)> = rows(connection, bindings, [], |row| {
        Ok((pair(row)?, row.get(2)?))
    })?;
    let locations: Vec<[String; 2]> = rows(connection, locations, [], pair)?;
    let folders: Vec<String> = rows(connection, folders, [], |row| row.get(0))?;
    let (mut repositories, mut remotes): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for (called, fingerprints) in bindings {
        repositories.extend(called);
        remotes.extend(remotes_in(&fingerprints));
    }
    for [path, observed] in locations {
        repositories.push(basename(&path));
        remotes.extend(remotes_in(&observed));
    }
    repositories.extend(folders.iter().map(|path| basename(path)));
    repositories.extend(remotes);
    Ok(json!({ "projects": projects.concat(), "repositories": repositories }))
}

/// How much the store holds, for the host's log as it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreSize {
    pub projects: i64,
    pub tasks: i64,
    pub threads: i64,
}

/// How much the store holds (`storeSize`).
pub fn store_size(connection: &Connection) -> Result<StoreSize, ReadError> {
    let sql = "SELECT (SELECT count(*) FROM projects), (SELECT count(*) FROM tasks), (SELECT count(*) FROM threads)";
    let size = first(connection, sql, [], |row| {
        Ok(StoreSize {
            projects: row.get(0)?,
            tasks: row.get(1)?,
            threads: row.get(2)?,
        })
    })?;
    size.ok_or_else(|| ReadError::unreadable("the store's size", "no row"))
}

fn basename(path: &str) -> String {
    let name = Path::new(path).file_name();
    name.map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The owners and names a list of remotes' addresses, as it is kept, carries.
fn remotes_in(list: &str) -> Vec<String> {
    let list: Value = serde_json::from_str(list).unwrap_or_default();
    let addresses = list.as_array().into_iter().flatten();
    addresses
        .filter_map(Value::as_str)
        .flat_map(remote_names)
        .collect()
}

/// The owner and name a remote's address carries: `github.com/owner/name.git`, `git@host:owner/name`.
fn remote_names(address: &str) -> Vec<String> {
    static OWNED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[:/]([^/:\s]+)/([^/\s]+?)(?:\.git)?/?$").expect("a pattern of our own")
    });
    let Some(found) = OWNED.captures(address) else {
        return Vec::new();
    };
    vec![found[1].to_owned(), found[2].to_owned()]
}

fn text(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<String>> {
    row.get(at)
}

/// What a report says of the store: the profile's migrations; the thread the report is about, by its task and project; and
/// the latest turns that ended with an error, and the task's own, by their ids.
pub struct Facts {
    pub migrations: Vec<Value>,
    pub thread: Value,
    pub turns: Vec<Value>,
}

pub fn facts(connection: &Connection, thread_id: Option<&str>) -> Result<Facts, ReadError> {
    let migrations: Rows = rows(
        connection,
        "SELECT migration_id, name FROM schema_migrations ORDER BY migration_id",
        [],
        |row| Ok(json!({ "id": row.get::<_, i64>(0)?, "name": text(row, 1)? })),
    );
    let thread: Option<(Option<String>, String)> = first(
        connection,
        "SELECT task_id, project_id FROM threads WHERE id = ?1",
        [thread_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let task_id = thread.as_ref().and_then(|(task_id, _)| task_id.clone());
    let turns: Rows = rows(
        connection,
        "SELECT td.id, td.thread_id, t.task_id, ps.agent_id AS agent, td.state, td.error_class, td.ended_at
            FROM turn_deliveries td
            JOIN provider_sessions ps ON ps.id = td.provider_session_id
            JOIN threads t ON t.id = td.thread_id
            WHERE td.id IN (
              SELECT id FROM turn_deliveries WHERE state = 'failed' ORDER BY requested_at DESC LIMIT 10
            ) OR (?1 IS NOT NULL AND t.task_id = ?1 AND td.id IN (
              SELECT d.id FROM turn_deliveries d JOIN threads h ON h.id = d.thread_id WHERE h.task_id = ?1 ORDER BY d.requested_at DESC LIMIT 15
            ))
            ORDER BY td.requested_at DESC",
        [&task_id],
        |row| {
            Ok(json!({
                "id": text(row, 0)?,
                "threadId": text(row, 1)?,
                "taskId": text(row, 2)?,
                "agent": text(row, 3)?,
                "state": text(row, 4)?,
                "errorClass": text(row, 5)?,
                "endedAt": text(row, 6)?,
            }))
        },
    );
    Ok(Facts {
        migrations: migrations?,
        thread: match thread {
            None => Value::Null,
            Some((task_id, project_id)) => {
                json!({ "taskId": task_id, "projectId": project_id })
            }
        },
        turns: turns?,
    })
}

/// How much the store holds, for the host's log as it starts.
pub struct Size {
    pub projects: i64,
    pub tasks: i64,
    pub threads: i64,
}

pub fn size(connection: &Connection) -> Result<Option<Size>, ReadError> {
    let sizes = "SELECT (SELECT count(*) FROM projects), (SELECT count(*) FROM tasks), (SELECT count(*) FROM threads)";
    first(connection, sizes, [], |row| {
        Ok(Size {
            projects: row.get(0)?,
            tasks: row.get(1)?,
            threads: row.get(2)?,
        })
    })
}

/// Whether it is an id of the kind with this prefix.
fn is_id(id: &str, prefix: &str) -> bool {
    let is_hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    (id.strip_prefix(prefix)).is_some_and(|rest| rest.len() == 32 && rest.bytes().all(is_hex))
}

/// Of these tasks and projects, the ones that are over: a task done or abandoned, a project removed, or either no longer
/// there at all. Ids that are neither are left out.
pub fn settled_among(connection: &Connection, ids: &[String]) -> Result<Vec<String>, ReadError> {
    let of = |prefix: &'static str| {
        let mut seen = HashSet::new();
        let its = ids.iter().filter(|id| is_id(id, prefix));
        its.filter(|id| seen.insert(*id))
            .cloned()
            .collect::<Vec<_>>()
    };
    let going = |of: &[String], query: &str| -> Result<HashSet<String>, ReadError> {
        if of.is_empty() {
            return Ok(HashSet::new());
        }
        let going: Vec<String> =
            rows(connection, query, [json!(of).to_string()], |row| row.get(0))?;
        Ok(going.into_iter().collect())
    };
    let (mut over, projects) = (of("task_"), of("proj_"));
    let tasks_going = going(
        &over,
        "SELECT id FROM tasks WHERE id IN (SELECT value FROM json_each(?1)) AND state NOT IN ('done', 'abandoned')",
    )?;
    let projects_going = going(
        &projects,
        "SELECT id FROM projects WHERE id IN (SELECT value FROM json_each(?1)) AND archived_at IS NULL",
    )?;
    over.extend(projects);
    over.retain(|id| !tasks_going.contains(id) && !projects_going.contains(id));
    Ok(over)
}

/// Where the record stands.
pub fn latest(connection: &Connection) -> Result<i64, ReadError> {
    let latest = "SELECT coalesce(max(cursor), 0) FROM change_log";
    Ok(first(connection, latest, [], |row| row.get(0))?.unwrap_or(0))
}

/// The tasks and projects that came to be over since `cursor`, and where the record stands then.
pub fn settled_since(
    connection: &Connection,
    cursor: i64,
) -> Result<(Vec<String>, i64), ReadError> {
    let changed: Vec<(String, i64)> = rows(
        connection,
        "SELECT aggregate_id, cursor FROM change_log WHERE cursor > ?1 AND aggregate_type IN ('task', 'project') ORDER BY cursor",
        [cursor],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let cursor = changed.last().map_or(cursor, |(_, at)| *at);
    let ids: Vec<String> = changed.into_iter().map(|(id, _)| id).collect();
    Ok((settled_among(connection, &ids)?, cursor))
}
