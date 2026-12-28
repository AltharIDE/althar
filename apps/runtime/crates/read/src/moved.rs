//! What the record says moved after a place in it (`readUpTo`, packages/runtime/src/read/queries/kit.ts): the tasks whose
//! cards it may change, and whether each can be brought up to it from the card as last written ([`crate::rework`]).

use std::collections::HashMap;

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;

/// The commands whose change of a task its card is brought up to: what they touch is read again whole.
const KNOWN: [&str; 7] = [
    "RenameTask",
    "SeeTask",
    "KeepTaskForLater",
    // What a task is allowed is its thread's to show: no card says it.
    "SetTaskAllowEverything",
    "SavePreset",
    "RemovePreset",
    "DeclinePresetOffer",
];

/// A change of the record's, by what it may move of the screens.
#[derive(Clone, Debug)]
pub struct Moving {
    pub cursor: i64,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    /// Who made it and the command that caused it, where one did.
    pub cause: Option<(String, String)>,
    /// Whether it is of a preset, which every card of a plan names one of.
    preset: bool,
    /// Whether all it changes of its task's card is known here.
    known: bool,
}

/// Every change after `after` and up to `to`, but for what the watcher said of cards, in order.
pub fn moving(connection: &Connection, after: i64, to: i64) -> Result<Vec<Moving>, ReadError> {
    rows(
        connection,
        concat!(
            "SELECT c.cursor, c.project_id, ",
            include_str!("sql/taskOfChange.sql"),
            " AS task_id, k.actor_id, k.command_id, c.aggregate_type,
          (SELECT m.method FROM api_commands m WHERE m.actor_id = k.actor_id AND m.command_id = k.command_id) AS method,
          -- What the change recorded, if it did: one that only says to read the task again names an event of before.
          (SELECT e.type FROM record_events e WHERE e.aggregate_type = c.aggregate_type AND e.aggregate_id = c.aggregate_id
            AND e.aggregate_revision = c.aggregate_revision AND e.occurred_at = c.changed_at LIMIT 1) AS event
        FROM change_log c LEFT JOIN change_log_causes k ON k.cursor = c.cursor
        WHERE c.cursor > ?1 AND c.cursor <= ?2 AND c.aggregate_type <> 'card' ORDER BY c.cursor"
        ),
        (after, to),
        |row| {
            let of: String = row.get(5)?;
            let method: Option<String> = row.get(6)?;
            let event: Option<String> = row.get(7)?;
            let known = match (of.as_str(), event.as_deref()) {
                ("task", Some("task.renamed" | "task.kept" | "task.allow_everything_set")) => true,
                // Its card in the coordinator's thread, touched so it is read again: the thread's item doesn't change.
                ("thread_item", _) => method.is_some_and(|method| KNOWN.contains(&method.as_str())),
                _ => false,
            };
            let cause: (Option<String>, Option<String>) = (row.get(3)?, row.get(4)?);
            Ok(Moving {
                cursor: row.get(0)?,
                project_id: row.get(1)?,
                task_id: row.get(2)?,
                cause: cause.0.zip(cause.1),
                preset: of == "preset",
                known,
            })
        },
    )
}

/// The tasks some changes moved, each with its project and whether its card can be brought up to them: a task's card says
/// how the tasks it waits for stand, and which wait for it, so as one moves, so do the cards of those it is linked with.
pub fn tasks_moved(
    connection: &Connection,
    changes: &[Moving],
) -> Result<HashMap<String, (String, bool)>, ReadError> {
    let mut moved: HashMap<String, (String, bool)> = HashMap::new();
    let mut add = |task: &str, project: &str, known: bool| {
        let one = moved
            .entry(task.to_owned())
            .or_insert_with(|| (project.to_owned(), true));
        one.1 &= known;
    };
    for change in changes {
        if let (Some(project), Some(task)) = (&change.project_id, &change.task_id) {
            add(task, project, change.known);
        }
    }
    if moved.is_empty() {
        return Ok(moved);
    }
    let linked: Vec<(String, String, String, String)> = rows(
        connection,
        "SELECT w.task_id, k.project_id, w.on_task_id, o.project_id FROM task_waits w
        JOIN tasks k ON k.id = w.task_id JOIN tasks o ON o.id = w.on_task_id",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let own: HashMap<String, bool> = (moved.iter())
        .map(|(id, (_, known))| (id.clone(), *known))
        .collect();
    for (task, task_project, on, on_project) in linked {
        for (id, project, with) in [(&task, &task_project, &on), (&on, &on_project, &task)] {
            if let Some(known) = own.get(with) {
                let one = moved
                    .entry(id.clone())
                    .or_insert_with(|| (project.clone(), true));
                one.1 &= known;
            }
        }
    }
    Ok(moved)
}

/// The tasks whose cards name a preset some changes may have moved: those with a plan, where one of the presets their
/// project has was saved, edited or removed. No change says so of a card, so the watcher says none for it.
pub fn plans_moved(connection: &Connection, changes: &[Moving]) -> Result<Vec<String>, ReadError> {
    let mut moved = Vec::new();
    let mut in_projects: Vec<&Option<String>> = (changes
        .iter()
        .filter(|change| change.preset)
        .map(|change| &change.project_id))
    .collect();
    in_projects.sort();
    in_projects.dedup();
    for project_id in in_projects {
        moved.extend(rows(
            connection,
            "SELECT DISTINCT task_id FROM task_plans WHERE ?1 IS NULL OR project_id = ?1",
            [project_id],
            |row| row.get(0),
        )?);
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
