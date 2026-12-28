//! Each task's card as its board and the home show it (packages/runtime/src/read/queries/{cards,boardProjections}.ts), as
//! far as it is read here: as it was last written, in `board_card_views`, where it still stands for its task, as a
//! screen opens on it.
//!
//! A card not kept, or no longer standing, is worked out from the task in the TypeScript (`standing.ts`): from its plan,
//! its run, its sessions, git. That comes with the layers it reads. Until then only a card that none of them say anything
//! of is worked out here ([`bare`]): a settled task with nothing on record but itself. Any other is owed, and so is the
//! read that needs it, as an answer without it, or with one that no longer stands, would be a wrong one.

use std::collections::{HashMap, HashSet};

use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Instance, ReadError};
use althar_wire::generated::{BoardTask, HomeTask, TaskKind, TaskPhase};
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::attention::blocker_abandoned;
use crate::json::{decoded, parse};
use crate::nulls::{SaysNulls, with_nulls};

/// How many settled tasks the board shows: the most recent.
pub const SETTLED_SHOWN: i64 = 30;

/// A task's row, as its board reads it: what its card must still stand for, and the card as it was last written.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardRow {
    pub id: String,
    pub state: String,
    pub created_at: String,
    pub settled_at: Option<String>,
    /// When the person kept it for later.
    pub kept_at: Option<String>,
    pub view: Option<String>,
}

impl BoardRow {
    /// A row of its id, state, when it was made, settled and kept, and its card as last written, in that order.
    pub fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            state: row.get(1)?,
            created_at: row.get(2)?,
            settled_at: row.get(3)?,
            kept_at: row.get(4)?,
            view: row.get(5)?,
        })
    }
}

/// The tasks that moved, as the record says, after the cards were last written (`readUpTo` and `movedSince` as the
/// watcher starts): their cards don't stand. None where no runtime said how far it had read.
///
/// The TypeScript reads the record once, as it starts; nothing writes it here, so each read finds the same.
pub fn moved_since_written(connection: &Connection) -> Result<HashSet<String>, ReadError> {
    let as_of = first(
        connection,
        "SELECT cursor FROM board_cards_as_of",
        [],
        |row| row.get::<_, i64>(0),
    )?;
    let Some(as_of) = as_of else {
        return Ok(HashSet::new());
    };
    let moved: Vec<Option<String>> = rows(
        connection,
        concat!(
            "SELECT DISTINCT ",
            include_str!("sql/taskOfChange.sql"),
            " AS task_id FROM change_log c
          WHERE c.cursor > ?1 AND c.project_id IS NOT NULL AND c.aggregate_type <> 'card'"
        ),
        [as_of],
        |row| row.get(0),
    )?;
    let mut moved: HashSet<String> = moved.into_iter().flatten().collect();
    if moved.is_empty() {
        return Ok(moved);
    }
    // A task's card says how the tasks it waits for stand, and which wait for it: as one moves, so do the cards of those
    // it is linked with.
    let linked: Vec<(String, String)> = rows(
        connection,
        "SELECT task_id, on_task_id FROM task_waits",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let with: Vec<String> = linked
        .into_iter()
        .flat_map(|(task, on)| {
            let task_moves = moved.contains(&on).then(|| task.clone());
            let on_moves = moved.contains(&task).then_some(on);
            [task_moves, on_moves]
        })
        .flatten()
        .collect();
    moved.extend(with);
    Ok(moved)
}

/// Whether a card kept for its task still stands for its row as the store has it now (`standsFor`).
fn stands_for(card: &BoardTask, row: &BoardRow) -> bool {
    card.state == row.state && card.settled_at == row.settled_at && card.kept_at == row.kept_at
}

/// Cards, each read once: those kept, but for the tasks that moved since.
pub struct Cards<'a> {
    connection: &'a Connection,
    instance: &'a Instance,
    moved: HashSet<String>,
}

impl<'a> Cards<'a> {
    pub fn new(connection: &'a Connection, instance: &'a Instance) -> Result<Self, ReadError> {
        Ok(Self {
            connection,
            instance,
            moved: moved_since_written(connection)?,
        })
    }

    /// A task as its board shows it (`getProjected`): none where it has no card.
    pub fn read(&self, row: &BoardRow) -> Result<Vec<BoardTask>, ReadError> {
        if let Some(view) = row
            .view
            .as_deref()
            .filter(|_| !self.moved.contains(&row.id))
        {
            // One another version wrote, that this one can't read, isn't shown.
            let view = parse(view);
            let cards = decoded::<Vec<BoardTask>>(Some(&view));
            if let Some(mut cards) =
                cards.filter(|cards| cards.iter().all(|card| stands_for(card, row)))
            {
                cards.say_nulls(&view);
                return Ok(cards);
            }
        }
        match bare(self.connection, row)? {
            Some(card) => Ok(vec![card]),
            None => Err(ReadError::Owed("a card worked out from its task")),
        }
    }

    /// A task's card as its item in the coordinator's thread shows it, by the task's id (`cardOfAtOnce`): as its board has
    /// it, but for what its board shows beside it; none where there is no such task, or it has no card.
    pub fn of_task(&self, task_id: &str) -> Result<Option<Value>, ReadError> {
        let row = first(
            self.connection,
            "SELECT k.id, k.state, k.created_at, k.settled_at, k.kept_at, v.view FROM tasks k
        LEFT JOIN board_card_views v ON v.task_id = k.id
        WHERE k.id = ?1",
            [task_id],
            BoardRow::read,
        )?;
        let Some(row) = row else {
            return Ok(None);
        };
        let Some(card) = self.read(&row)?.into_iter().next() else {
            return Ok(None);
        };
        let mut card = serde_json::to_value(card)
            .map_err(|error| ReadError::unreadable(format!("the card of {task_id}"), error))?;
        if let Some(card) = card.as_object_mut() {
            for beside in [
                "state",
                "createdAt",
                "settledAt",
                "changed",
                "here",
                "nothingBuilt",
            ] {
                card.remove(beside);
            }
        }
        Ok(Some(card))
    }

    /// The tasks the home shows, across every project, as their cards on the board say them (`homeTasks`): open ones,
    /// and the merged ones a board still shows, which can be ready again.
    pub fn home(&self) -> Result<Vec<HomeTask>, ReadError> {
        let projects: Vec<String> = rows(
            self.connection,
            "SELECT id FROM projects WHERE archived_at IS NULL",
            [],
            |row| row.get(0),
        )?;
        let mut found: Vec<(String, BoardRow)> = Vec::new();
        for project in projects {
            let shown = rows(
                self.connection,
                include_str!("sql/homeTasks.sql"),
                (&project, &self.instance.device_id, SETTLED_SHOWN),
                |row| {
                    let candidate: i64 = row.get(6)?;
                    let task = BoardRow {
                        id: row.get(0)?,
                        state: row.get(2)?,
                        created_at: row.get(3)?,
                        settled_at: row.get(4)?,
                        kept_at: row.get(5)?,
                        view: row.get(7)?,
                    };
                    // A settled task no longer the person's returns for an agent on it too, and none is here.
                    Ok((candidate != 0).then_some(task))
                },
            )?;
            found.extend(
                shown
                    .into_iter()
                    .flatten()
                    .map(|row| (project.clone(), row)),
            );
        }
        found.sort_by(|(_, a), (_, b)| {
            let key = |row: &'_ BoardRow| (row.created_at.clone(), row.id.clone());
            key(a).cmp(&key(b))
        });
        let mut tasks = Vec::new();
        for (project, row) in &found {
            for card in self.read(row)?.into_iter().filter(on_home) {
                tasks.push(at_home(card, project)?);
            }
        }
        Ok(tasks)
    }
}

/// Whether the home shows a task (`onHome`): running, stopped or waiting on a call, ready to accept, or a plan waiting for
/// a task that was abandoned.
pub fn on_home(card: &BoardTask) -> bool {
    use TaskPhase::{Ready, Running, Stopped, Waiting};
    matches!(card.phase, Running | Waiting | Stopped | Ready)
        || blocker_abandoned(card.phase, card.waits_for.as_deref())
}

/// A board's card as the home has it: with its project.
fn at_home(card: BoardTask, project_id: &str) -> Result<HomeTask, ReadError> {
    let id = card.task_id.clone();
    let unreadable =
        |error: serde_json::Error| ReadError::unreadable(format!("the card of {id}"), error);
    let mut card = serde_json::to_value(card).map_err(unreadable)?;
    if let Some(card) = card.as_object_mut() {
        card.insert("projectId".to_owned(), project_id.into());
    }
    with_nulls(&card).map_err(unreadable)
}

/// The card of a settled task with nothing on record but itself, its thread and its place on a board, or none for any
/// other: what `standing.ts` says of one, where every part it reads is absent. Every table that names a task or a thread
/// is looked in, but those that keep what was worked out or looked at (`a_bare_task_is_looked_for_everywhere`).
fn bare(connection: &Connection, row: &BoardRow) -> Result<Option<BoardTask>, ReadError> {
    let found: Option<HashMap<&str, String>> = first(
        connection,
        include_str!("sql/bareTask.sql"),
        [&row.id],
        |found| {
            Ok(HashMap::from([
                ("threadId", found.get(0)?),
                ("title", found.get(1)?),
                ("slug", found.get(2)?),
            ]))
        },
    )?;
    let Some(found) = found else {
        return Ok(None);
    };
    let mut card = json!({
        "taskId": row.id,
        "threadId": found["threadId"],
        "title": found["title"],
        "slug": found["slug"],
        "phase": TaskPhase::Settled,
        "kind": TaskKind::Change,
        "errands": [],
        "handed": null,
        "reviewing": null,
        "plan": null,
        "issue": null,
        "change": null,
        "earlier": [],
        "unshipped": null,
        "step": null,
        "followUp": false,
        "summary": null,
        "lead": null,
        "leadModel": null,
        "leadEffort": null,
        "branch": null,
        "startedAt": null,
        "waits": null,
        "queued": null,
        "automation": null,
        "state": row.state,
        "createdAt": row.created_at,
        "settledAt": row.settled_at,
        "changed": null,
        "here": [],
    });
    if let Some(card) = card.as_object_mut().filter(|_| row.state == "abandoned") {
        card.insert("discarded".to_owned(), true.into());
    }
    with_nulls(&card)
        .map(Some)
        .map_err(|error| ReadError::unreadable(format!("the card of {}", row.id), error))
}

#[cfg(test)]
mod tests {
    /// Tables that name a task or a thread and say nothing its card reads: what was worked out from it, what was looked
    /// for or at, and what the task is to others.
    const ASIDE: [&str; 9] = [
        "board_card_views",
        "change_log_of",
        "finder_rows",
        "pins",
        "setting_changes",
        "task_model_keeps",
        "task_search_rows",
        "tasks",
        "threads",
    ];

    #[test]
    fn a_bare_task_is_looked_for_everywhere() {
        let schema = include_str!("../../../../../packages/persistence-sqlite/schema.sql");
        let looked = include_str!("sql/bareTask.sql");
        let mut tables = 0;
        for table in schema.split("CREATE TABLE ").skip(1) {
            let name = table.split([' ', '(']).next().unwrap().trim_matches('"');
            let columns = table.split(";").next().unwrap();
            let names = columns.lines().any(|line| {
                let column = line.trim().split(' ').next().unwrap().trim_matches('"');
                column.ends_with("task_id") || column.ends_with("thread_id")
            });
            if names && !ASIDE.contains(&name) {
                tables += 1;
                assert!(looked.contains(&format!("FROM {name} ")), "{name}");
            }
        }
        assert!(tables > 25, "{tables}");
    }
}
