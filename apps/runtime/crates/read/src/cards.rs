//! Each task's card as its board and the home show it (packages/runtime/src/read/queries/{cards,boardProjections}.ts):
//! as it was last written, in `board_card_views`, where it still stands for its task, as a screen opens on it; else worked
//! out from its task ([`crate::standing`]).
//!
//! No read is refused for a card. One moved before this runtime opened, or never written, is worked out from the record
//! alone, at once, and the watcher looks at it again with git, which the feed says where it comes out otherwise. One moved
//! since is worked out with git, so what a person did is in the next they read. How far the cards as written stand is
//! only what `board_cards_as_of` says, which any runtime writes now and then: behind, it costs cards worked out again.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::{BoardTask, HomeTask, TaskPhase};
use rusqlite::Connection;
use serde_json::Value;

use crate::attention::blocker_abandoned;
use crate::json::{decoded, parse};
use crate::moved::{cards_as_of, moving, others_moved, tasks_moved};
use crate::nulls::{SaysNulls, with_nulls};
use crate::standing::asked::Asked;
use crate::standing::facts::Facts;
use crate::standing::line::{Places, places};
use crate::standing::on_board::on_board;
use crate::{Reading, feed};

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

/// Cards, each read once.
///
/// The TypeScript reads what moved after they were written once, as it starts, and works each out as it is asked for; a
/// read here finds it for itself, so none waits for the watcher (`card_watcher`).
pub struct Cards<'a> {
    connection: &'a Connection,
    reading: &'a Reading,
    /// Each task that moved since the cards were written, with the last change that moved it.
    moved: HashMap<String, i64>,
    /// How far the feed is.
    at: i64,
    now: i64,
    nothing: Asked,
    /// Who holds the places agents work in, read once a card waits for one.
    places: OnceCell<Places>,
}

/// A card worked out, and when it would first come out otherwise as time passes alone.
pub struct Out {
    pub card: Value,
    pub until: Option<i64>,
}

impl Out {
    /// Whether it says where it stands among other tasks, which move it with no change of its own.
    pub fn is_among(&self) -> bool {
        let queued = self.card.get("queued");
        queued.is_some_and(|queued| !queued.is_null())
            || self.card.pointer("/plan/localTaken").is_some()
    }

    /// When the clock alone moves it next, where that can be told.
    pub fn turns_at(&self) -> Option<i64> {
        self.until.filter(|_| !self.is_among())
    }
}

impl<'a> Cards<'a> {
    pub fn new(connection: &'a Connection, reading: &'a Reading) -> Result<Self, ReadError> {
        let mut moved: HashMap<String, i64> = HashMap::new();
        let at = feed::cursor(connection)?;
        // No runtime said how far it had read: they stand.
        if let Some(as_of) = cards_as_of(connection)? {
            let changes = moving(connection, as_of, at)?;
            let tasks = tasks_moved(connection, &changes)?;
            moved.extend(tasks.into_iter().map(|(id, (_, cursor))| (id, cursor)));
            for (id, cursor) in others_moved(connection, &changes)? {
                let one = moved.entry(id).or_insert(cursor);
                *one = cursor.max(*one);
            }
        }
        Ok(Self {
            connection,
            reading,
            moved,
            at,
            now: reading.clock.now_millis(),
            nothing: Asked::nothing(),
            places: OnceCell::new(),
        })
    }

    /// A task's card worked out from its task, git asked where `details`; none where it has none.
    pub fn work_out(&self, row: &BoardRow, details: bool) -> Result<Option<Out>, ReadError> {
        let asked = if details {
            &*self.reading.asked
        } else {
            &self.nothing
        };
        let facts = Facts::new(self.connection, self.reading, self.now, asked, details);
        let places = match self.places.get() {
            Some(places) => places,
            None => {
                let read = places(
                    self.connection,
                    self.reading.config.machine,
                    &self.reading.minding,
                )?;
                self.places.get_or_init(|| read)
            }
        };
        let card = on_board(&facts, places, row)?;
        Ok(card.map(|card| {
            let mut card = card.into();
            whole(&mut card);
            Out {
                card,
                until: facts.until(),
            }
        }))
    }

    /// A task's card as last written, where it stands for its row.
    fn written(&self, row: &BoardRow) -> Option<Vec<BoardTask>> {
        let view = row.view.as_deref()?;
        if let Some(moved) = self.moved.get(&row.id)
            && !self.reading.looked.stands(&row.id, view, *moved)
        {
            return None;
        }
        // One another version wrote, that this one can't read, isn't shown.
        let said = parse(view);
        let mut cards = decoded::<Vec<BoardTask>>(Some(&said))?;
        cards.iter().all(|card| stands_for(card, row)).then(|| {
            cards.say_nulls(&said);
            cards
        })
    }

    /// A task as its board shows it: none where it has no card.
    pub fn read(&self, row: &BoardRow) -> Result<Option<BoardTask>, ReadError> {
        Ok(self.read_timed(row)?.0)
    }

    /// The same, with when the clock alone moves it next: known of one worked out in this run, git asked, where other tasks
    /// don't move it too.
    pub fn read_timed(
        &self,
        row: &BoardRow,
    ) -> Result<(Option<BoardTask>, Option<i64>), ReadError> {
        let looked = &self.reading.looked;
        if let (Some(cards), Some(view)) = (self.written(row), &row.view) {
            self.reading.shows(&row.id, view, self.at);
            return Ok((cards.into_iter().next(), looked.turns_at(&row.id, view)));
        }
        let moved = self.moved.get(&row.id);
        let details = moved.is_some_and(|moved| looked.is_since_opening(*moved));
        let out = self.work_out(row, details)?;
        let turns_at = (out.as_ref()).filter(|_| details).and_then(Out::turns_at);
        let view = Value::Array(out.into_iter().map(|out| out.card).collect());
        (self.reading).shows(&row.id, &view.to_string(), self.at);
        let cards: Vec<BoardTask> = with_nulls(&view)
            .map_err(|error| ReadError::unreadable(format!("the card of {}", row.id), error))?;
        Ok((cards.into_iter().next(), turns_at))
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

    /// A task's card as its item in the coordinator's thread shows it, by the task's id (`cardOfAtOnce`): as its board has
    /// it, but for what its board shows beside it; none where there is no such task, or it has no card.
    pub fn of_task(&self, task_id: &str) -> Result<Option<Value>, ReadError> {
        let Some((_, row)) = self.row(task_id)? else {
            return Ok(None);
        };
        let Some(card) = self.read(&row)? else {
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
        let mut open: HashSet<String> = HashSet::new();
        let minding = &self.reading.minding;
        let sessions = minding.now().sessions();
        let mut active: HashSet<String> = HashSet::new();
        active.extend(sessions.into_iter().map(|one| one.agent.task_id));
        for project in projects {
            let shown = rows(
                self.connection,
                include_str!("sql/homeTasks.sql"),
                (&project, &self.reading.instance.device_id, SETTLED_SHOWN),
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
                    // A settled task no longer the person's returns for an agent on it too, and for its next pull request.
                    let is_under_way = active.contains(&task.id) || minding.opens_next(&task.id);
                    Ok((task, candidate != 0 || is_under_way))
                },
            )?;
            open.extend(shown.iter().map(|(row, _)| row.id.clone()));
            let candidates = shown.into_iter().filter(|(_, candidate)| *candidate);
            found.extend(candidates.map(|(row, _)| (project.clone(), row)));
        }
        // What is kept of a task's worktrees goes once it is settled: the home reads every open one.
        let keeping = &self.reading.keeping;
        keeping.forget(|owner| !open.contains(&owner.task_id));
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

/// Writes each number with nothing after its point as JavaScript does, without one: a card is told from the one written
/// before by what each says.
pub(crate) fn whole(value: &mut Value) {
    /// The most JavaScript counts to one by one.
    const MOST: f64 = 9_007_199_254_740_991.0;
    match value {
        Value::Number(number) => {
            if let Some(float) = number.as_f64().filter(|_| number.is_f64())
                && float.fract() == 0.0
                && float.abs() <= MOST
            {
                *value = (float as i64).into();
            }
        }
        Value::Array(all) => all.iter_mut().for_each(whole),
        Value::Object(all) => all.values_mut().for_each(whole),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_whole_number_has_no_point() {
        let mut card =
            json!({ "have": 3.0, "of": [0.0, -2.0, 1.5, 7], "far": 1e300, "said": "3.0" });
        whole(&mut card);
        let written = r#"{"far":1e+300,"have":3,"of":[0,-2,1.5,7],"said":"3.0"}"#;
        assert_eq!(card, serde_json::from_str::<Value>(written).unwrap());
        assert!(card["have"].is_i64());
    }
}
