//! What the record says moved after a place in it (`readUpTo`, packages/runtime/src/read/queries/kit.ts): the tasks whose
//! cards it may change.

use std::collections::{BTreeMap, HashMap};

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;

/// A change of the record's, by what it may move of the screens.
#[derive(Clone, Debug)]
pub struct Moving {
    pub cursor: i64,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    /// Who made it and the command that caused it, where one did.
    pub cause: Option<(String, String)>,
    /// What it is of.
    of: String,
}

/// Every change after `after` and up to `to`, but for what the watcher said of cards, in order.
pub fn moving(connection: &Connection, after: i64, to: i64) -> Result<Vec<Moving>, ReadError> {
    rows(
        connection,
        concat!(
            "SELECT c.cursor, c.project_id, ",
            include_str!("sql/taskOfChange.sql"),
            " AS task_id, k.actor_id, k.command_id, c.aggregate_type
        FROM change_log c LEFT JOIN change_log_causes k ON k.cursor = c.cursor
        WHERE c.cursor > ?1 AND c.cursor <= ?2 AND c.aggregate_type <> 'card' ORDER BY c.cursor"
        ),
        (after, to),
        |row| {
            let cause: (Option<String>, Option<String>) = (row.get(3)?, row.get(4)?);
            Ok(Moving {
                cursor: row.get(0)?,
                project_id: row.get(1)?,
                task_id: row.get(2)?,
                cause: cause.0.zip(cause.1),
                of: row.get(5)?,
            })
        },
    )
}

/// The tasks some changes moved, each with its project and the last that did: a task's card says how the tasks it waits
/// for stand, and which wait for it, so as one moves, so do the cards of those it is linked with.
pub fn tasks_moved(
    connection: &Connection,
    changes: &[Moving],
) -> Result<HashMap<String, (String, i64)>, ReadError> {
    let mut own: HashMap<String, (String, i64)> = HashMap::new();
    for change in changes {
        if let (Some(project), Some(task)) = (&change.project_id, &change.task_id) {
            own.insert(task.clone(), (project.clone(), change.cursor));
        }
    }
    if own.is_empty() {
        return Ok(own);
    }
    let linked: Vec<(String, String, String, String)> = rows(
        connection,
        "SELECT w.task_id, k.project_id, w.on_task_id, o.project_id FROM task_waits w
        JOIN tasks k ON k.id = w.task_id JOIN tasks o ON o.id = w.on_task_id",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let mut moved = own.clone();
    for (task, task_project, on, on_project) in linked {
        for (id, project, with) in [(&task, &task_project, &on), (&on, &on_project, &task)] {
            if let Some((_, cursor)) = own.get(with) {
                let one = moved
                    .entry(id.clone())
                    .or_insert_with(|| (project.clone(), *cursor));
                one.1 = one.1.max(*cursor);
            }
        }
    }
    Ok(moved)
}

/// The tasks whose cards say what some changes of no task may have moved, each with the last that did: those with a plan,
/// which names one of the presets, where a preset was saved, edited or removed; and the open ones of a project whose rules
/// changed. No change says so of a card, so the watcher says none for it.
pub fn others_moved(
    connection: &Connection,
    changes: &[Moving],
) -> Result<HashMap<String, i64>, ReadError> {
    let mut by: BTreeMap<(&str, &Option<String>), i64> = BTreeMap::new();
    for change in changes.iter().filter(|change| change.task_id.is_none()) {
        let of = match change.of.as_str() {
            "preset" => {
                "SELECT DISTINCT task_id FROM task_plans WHERE ?1 IS NULL OR project_id = ?1"
            }
            "policy" => "SELECT id FROM tasks WHERE state IN ('draft', 'open') AND project_id = ?1",
            _ => continue,
        };
        by.insert((of, &change.project_id), change.cursor);
    }
    let mut moved: HashMap<String, i64> = HashMap::new();
    for ((of, project_id), cursor) in by {
        for task_id in rows(connection, of, [project_id], |row| row.get::<_, String>(0))? {
            let one = moved.entry(task_id).or_default();
            *one = cursor.max(*one);
        }
    }
    Ok(moved)
}

/// How far the record had been read for the cards as they are written; none where no runtime said it yet.
pub fn cards_as_of(connection: &Connection) -> Result<Option<i64>, ReadError> {
    first(
        connection,
        "SELECT cursor FROM board_cards_as_of",
        [],
        |row| row.get(0),
    )
}
