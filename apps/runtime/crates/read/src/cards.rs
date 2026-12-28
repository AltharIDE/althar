//! Each task's card as its board and the home show it (packages/runtime/src/read/queries/{cards,boardProjections}.ts), as
//! far as it is read here: as it was last written, in `board_card_views`, where it still stands for its task, as a
//! screen opens on it; and where its task moved since, brought up to what moved ([`crate::rework`]).
//!
//! A card not kept, or moved by what isn't known here, is worked out from the task in the TypeScript (`standing.ts`):
//! from its plan, its run, its sessions, git. That comes with the layers it reads. Until then only a card that none of
//! them say anything of is worked out here ([`bare`]): a settled task with nothing on record but itself. Any other is
//! owed, and so is the read that needs it, as an answer without it, or with one that no longer stands, would be a wrong
//! one.

use std::collections::HashMap;

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Instance, ReadError};
use althar_wire::generated::{BoardTask, HomeTask, TaskKind, TaskPhase};
use rusqlite::Connection;
use serde_json::Value;

use crate::attention::blocker_abandoned;
use crate::feed;
use crate::json::{decoded, parse};
use crate::moved::{cards_as_of, moving, plans_moved, tasks_moved};
use crate::nulls::{SaysNulls, with_nulls};
use crate::rework::reworked;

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

/// Whether a card kept for its task still stands for its row as the store has it now (`standsFor`).
fn stands_for(card: &BoardTask, row: &BoardRow) -> bool {
    card.state == row.state && card.settled_at == row.settled_at && card.kept_at == row.kept_at
}

/// Cards, each read once: as last written, those whose tasks moved since brought up to it.
///
/// The TypeScript reads what moved after they were written once, as it starts, and works each out as it is asked for; a
/// read here finds it for itself, so none waits for the watcher (`card_watcher`).
pub struct Cards<'a> {
    connection: &'a Connection,
    instance: &'a Instance,
    /// Each task that moved since the cards were written, and whether its card can be brought up to it.
    moved: HashMap<String, bool>,
}

impl<'a> Cards<'a> {
    pub fn new(connection: &'a Connection, instance: &'a Instance) -> Result<Self, ReadError> {
        let mut moved: HashMap<String, bool> = HashMap::new();
        // No runtime said how far it had read: they stand.
        if let Some(as_of) = cards_as_of(connection)? {
            let changes = moving(connection, as_of, feed::cursor(connection)?)?;
            moved.extend(
                (tasks_moved(connection, &changes)?.into_iter())
                    .map(|(id, (_, known))| (id, known)),
            );
            for id in plans_moved(connection, &changes)? {
                moved.entry(id).or_insert(true);
            }
        }
        Ok(Self {
            connection,
            instance,
            moved,
        })
    }

    /// A task's card as its board shows it, as the text its view is kept as, with the card itself (`getProjected`): none
    /// where it has no card.
    pub fn written(&self, row: &BoardRow) -> Result<(String, Vec<BoardTask>), ReadError> {
        let view = match (&row.view, self.moved.get(&row.id)) {
            (Some(view), None) => Some(view.clone()),
            (Some(view), Some(true)) => reworked(self.connection, row, view)?,
            _ => None,
        };
        if let Some(view) = view {
            // One another version wrote, that this one can't read, isn't shown.
            let said = parse(&view);
            let cards = decoded::<Vec<BoardTask>>(Some(&said));
            if let Some(mut cards) =
                cards.filter(|cards| cards.iter().all(|card| stands_for(card, row)))
            {
                cards.say_nulls(&said);
                return Ok((view, cards));
            }
        }
        let Some(card) = bare(self.connection, row)? else {
            return Err(ReadError::Owed("a card worked out from its task"));
        };
        let view = Json::List(vec![card]).text();
        let cards = with_nulls(&parse(&view))
            .map_err(|error| ReadError::unreadable(format!("the card of {}", row.id), error))?;
        Ok((view, cards))
    }

    /// Whether a card worked out as `view` is as it was last said: its text is what was written as that was, and nothing
    /// moved it since but what can't move the calls it waits on.
    pub fn as_said(&self, row: &BoardRow, view: &str) -> bool {
        row.view.as_deref() == Some(view) && self.moved.get(&row.id) != Some(&false)
    }

    /// A task as its board shows it: none where it has no card.
    pub fn read(&self, row: &BoardRow) -> Result<Vec<BoardTask>, ReadError> {
        Ok(self.written(row)?.1)
    }

    /// A task's row, as its board reads it, with its project; none where there is no such task.
    pub fn row(&self, task_id: &str) -> Result<Option<(String, BoardRow)>, ReadError> {
        first(
            self.connection,
            "SELECT k.id, k.state, k.created_at, k.settled_at, k.kept_at, v.view, k.project_id FROM tasks k
        LEFT JOIN board_card_views v ON v.task_id = k.id
        WHERE k.id = ?1",
            [task_id],
            |row| Ok((row.get(6)?, BoardRow::read(row)?)),
        )
    }

    /// Every card moved since they were all written, brought up to it, as its view keeps it; none where one can't be.
    pub fn all_moved(&self) -> Result<Option<Vec<(String, String)>>, ReadError> {
        let mut views = Vec::with_capacity(self.moved.len());
        for task_id in self.moved.keys() {
            let Some((_, row)) = self.row(task_id)? else {
                continue;
            };
            match self.written(&row) {
                Ok((view, _)) => views.push((task_id.clone(), view)),
                Err(ReadError::Owed(_)) => return Ok(None),
                Err(error) => return Err(error),
            }
        }
        Ok(Some(views))
    }

    /// A task's card as its item in the coordinator's thread shows it, by the task's id (`cardOfAtOnce`): as its board has
    /// it, but for what its board shows beside it; none where there is no such task, or it has no card.
    pub fn of_task(&self, task_id: &str) -> Result<Option<Value>, ReadError> {
        let Some((_, row)) = self.row(task_id)? else {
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
fn bare(connection: &Connection, row: &BoardRow) -> Result<Option<Json>, ReadError> {
    let found: Option<(String, String, String)> = first(
        connection,
        include_str!("sql/bareTask.sql"),
        [&row.id],
        |found| Ok((found.get(0)?, found.get(1)?, found.get(2)?)),
    )?;
    let nothing = || Json::List(Vec::new());
    Ok(found.map(|(thread_id, title, slug)| {
        fields! {
            "taskId" => &row.id,
            "errands" => nothing(),
            "threadId" => thread_id,
            "title" => title,
            "slug" => slug,
            "phase" => TaskPhase::Settled.as_str(),
            "kind" => TaskKind::Change.as_str(),
            "handed" => Json::Null,
            "reviewing" => Json::Null,
            "plan" => Json::Null,
            "issue" => Json::Null,
            "change" => Json::Null,
            "earlier" => nothing(),
            "unshipped" => Json::Null,
            "step" => Json::Null,
            "followUp" => false,
            "summary" => Json::Null,
            "lead" => Json::Null,
            "leadModel" => Json::Null,
            "leadEffort" => Json::Null,
            "branch" => Json::Null,
            "startedAt" => Json::Null,
            "waits" => Json::Null,
            "queued" => Json::Null,
            "discarded" if (row.state == "abandoned").then_some(true),
            "automation" => Json::Null,
            "state" => row.state.as_str(),
            "createdAt" => row.created_at.as_str(),
            "settledAt" => row.settled_at.as_deref(),
            "changed" => Json::Null,
            "here" => nothing(),
        }
    }))
}

#[cfg(test)]
mod tests {
    /// Tables that name a task or a thread and say nothing its card reads: what was worked out from it, what was looked
    /// for or at, and what the task is to others.
    const ASIDE: [&str; 10] = [
        "board_card_views",
        "change_log_of",
        "finder_rows",
        "pins",
        // One saved from it is said only on an offer, which only a plan is made.
        "presets",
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
