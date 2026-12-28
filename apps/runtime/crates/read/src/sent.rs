//! What a watch's changes are sent with (`objectsFor`, packages/runtime/src/read/queries/objects.ts): the objects they
//! moved of what the watch asked for, each once, with the last of the batch that moved it. Each says where the feed stood
//! as it was made (`at`), which is after every change of the batch.
//!
//! The TypeScript keeps what it made for the next watch, as each may read a card's worktrees; one made here is a few
//! reads of the store, so each watch makes its own.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use althar_rt_store::ReadError;
use althar_wire::generated::{FeedObject, GoneObjectOf, ItemObject, ObjectsWanted, ProjectObject};
use rusqlite::Connection;

use crate::Reading;
use crate::calls::{CallRow, call_rows};
use crate::cards::Cards;
use crate::collections::settled_totals;
use crate::feed::{self, ThreadChange};
use crate::home::projects_listed;
use crate::items::item_shown;
use crate::objects::{BY_RECORD, Found, Moving, gone, items_moved, own_card, task_card};

/// What a change moves of items in the thread it is in, found by its own record.
const IN_THREAD: [&str; 4] = [
    "thread_item",
    "user_input",
    "turn_delivery",
    "provider_session",
];
/// What moves the projects as listed: the one of the contract's places a project's object stands for
/// (packages/contracts/src/sync/touches.ts, `PROJECTS`).
const PROJECTS: [&str; 8] = [
    "project",
    "policy",
    "card",
    "task",
    "run",
    "provider_session",
    "turn_delivery",
    "attention_request",
];

/// An object a change moved. In the order the objects of a change are sent in: by kind, then id.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Moved {
    Card(String),
    /// An item, and the thread it is in.
    Item(String, String),
    Project(String),
}

/// The objects a batch of a watch's changes moved, of what it asked for, by the cursor of the change each goes with. A
/// change that moved some, all of them sent with later changes, is given none: the client has them coming. One whose
/// objects couldn't all be made, or that moved items not found cheaply, is left out, and goes without, so the client
/// reads again what it touched.
pub fn objects_for(
    connection: &Connection,
    reading: &Reading,
    changes: &[ThreadChange],
    wanted: &ObjectsWanted,
) -> Result<HashMap<i64, Vec<FeedObject>>, ReadError> {
    let wants = |kind: &str| wanted.kinds.iter().any(|one| one == kind);
    let threads: HashSet<&str> = (wanted.threads.iter().flatten())
        .map(String::as_str)
        .collect();
    let items = if wants("item") && !threads.is_empty() {
        found_for(connection, changes, &threads)?
    } else {
        HashMap::new()
    };
    let mut sent: HashMap<i64, Vec<FeedObject>> = HashMap::new();
    let mut unmade: HashSet<i64> = HashSet::new();
    let mut moved_at: BTreeMap<Moved, i64> = BTreeMap::new();
    for change in changes {
        let mut moved = Vec::new();
        if wants("card") && change.aggregate_type == "card" {
            moved.push(Moved::Card(change.aggregate_id.clone()));
        }
        if let Some(project_id) = &change.project_id
            && wants("project")
            && PROJECTS.contains(&change.aggregate_type.as_str())
        {
            moved.push(Moved::Project(project_id.clone()));
        }
        match items.get(&change.cursor) {
            Some(None) => {
                unmade.insert(change.cursor);
                continue;
            }
            Some(Some(its)) => moved.extend(
                (its.iter())
                    .filter(|item| threads.contains(item.thread_id.as_str()))
                    .map(|item| Moved::Item(item.id.clone(), item.thread_id.clone())),
            ),
            None => {}
        }
        if !moved.is_empty() {
            sent.insert(change.cursor, Vec::new());
        }
        for one in moved {
            moved_at.insert(one, change.cursor);
        }
    }
    if moved_at.is_empty() {
        return Ok(sent);
    }
    let making = Making::new(connection, reading)?;
    for (moved, cursor) in moved_at {
        match making.object(&moved) {
            Ok(object) => sent.entry(cursor).or_default().push(object),
            Err(error) => {
                tracing::warn!(object = ?moved, error = %error, "Could not make an object for the feed: its change goes without one");
                unmade.insert(cursor);
            }
        }
    }
    sent.retain(|cursor, _| !unmade.contains(cursor));
    Ok(sent)
}

/// The items each of a batch's changes moved through the records they show, by cursor: of a change in a thread the watch
/// follows, by its own record, and of one that moves an item wherever it is, by the record it stands for.
fn found_for(
    connection: &Connection,
    changes: &[ThreadChange],
    threads: &HashSet<&str>,
) -> Result<HashMap<i64, Found>, ReadError> {
    let followed = |change: &&ThreadChange| {
        let kind = change.aggregate_type.as_str();
        let thread = change.thread_id.as_deref();
        BY_RECORD.contains(&kind)
            || (IN_THREAD.contains(&kind) && thread.is_some_and(|id| threads.contains(id)))
    };
    let mine: Vec<&ThreadChange> = changes.iter().filter(followed).collect();
    let moving: Vec<Moving> = (mine.iter())
        .map(|change| Moving {
            aggregate_type: change.aggregate_type.clone(),
            aggregate_id: change.aggregate_id.clone(),
            thread_id: change.thread_id.clone(),
        })
        .collect();
    let found = items_moved(connection, &moving)?;
    Ok(mine.iter().map(|change| change.cursor).zip(found).collect())
}

/// Makes a batch's objects, at one place in the feed: what several are read from is read once.
struct Making<'a> {
    connection: &'a Connection,
    reading: &'a Reading,
    at: i64,
    cards: Cards<'a>,
    listed: OnceCell<Vec<ProjectObject>>,
}

impl<'a> Making<'a> {
    fn new(connection: &'a Connection, reading: &'a Reading) -> Result<Self, ReadError> {
        Ok(Self {
            connection,
            reading,
            at: feed::cursor(connection)?,
            cards: Cards::new(connection, &reading.instance)?,
            listed: OnceCell::new(),
        })
    }

    fn object(&self, moved: &Moved) -> Result<FeedObject, ReadError> {
        match moved {
            Moved::Card(id) => self.card(id),
            Moved::Item(id, thread_id) => self.item(thread_id, id),
            Moved::Project(id) => self.project(id),
        }
    }

    fn calls(&self, project_id: &str) -> Result<Vec<CallRow>, ReadError> {
        call_rows(self.connection, Some(project_id))
    }

    /// A task's card, or a project's own calls.
    fn card(&self, id: &str) -> Result<FeedObject, ReadError> {
        if let Some((project_id, row)) = self.cards.row(id)? {
            let card = self.cards.read(&row)?.into_iter().next();
            let calls = self.calls(&project_id)?;
            let device_id = &self.reading.instance.device_id;
            return Ok(task_card(device_id, &project_id, id, self.at, &calls, card));
        }
        let project = self
            .connection
            .prepare_cached("SELECT 1 FROM projects WHERE id = ?1")?
            .exists([id])?;
        if !project {
            return Ok(gone(GoneObjectOf::Card, id, self.at));
        }
        Ok(own_card(id, self.at, &self.calls(id)?))
    }

    /// A thread's item as a window reads it: gone where the thread keeps it for Althar alone, or has it no more.
    fn item(&self, thread_id: &str, id: &str) -> Result<FeedObject, ReadError> {
        let instance = &self.reading.instance;
        let item = match item_shown(self.connection, instance, &self.cards, thread_id, id) {
            Ok(Some(item)) => item,
            Ok(None) | Err(ReadError::NotFound { .. }) => {
                return Ok(gone(GoneObjectOf::Item, id, self.at));
            }
            Err(error) => return Err(error),
        };
        Ok(FeedObject::ItemObject(ItemObject {
            at: self.at,
            id: id.to_owned(),
            item: Some(item),
            kind: Default::default(),
            thread_id: thread_id.to_owned(),
            extra: Default::default(),
        }))
    }

    /// A project as the projects list it; gone where it is archived or removed.
    fn project(&self, id: &str) -> Result<FeedObject, ReadError> {
        let listed = match self.listed.get() {
            Some(listed) => listed,
            None => {
                let projects = projects_listed(self.connection, self.reading)?;
                let settled = settled_totals(self.connection)?;
                let objects = projects.into_iter().map(|project| ProjectObject {
                    at: self.at,
                    id: project.id.clone(),
                    kind: Default::default(),
                    settled_total: settled.get(&project.id).copied().unwrap_or(0),
                    project,
                    extra: Default::default(),
                });
                self.listed.get_or_init(|| objects.collect())
            }
        };
        Ok(match listed.iter().find(|project| project.id == id) {
            Some(project) => FeedObject::ProjectObject(project.clone()),
            None => gone(GoneObjectOf::Project, id, self.at),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What moves the projects as listed is the contract's to say (packages/contracts/src/sync/touches.ts).
    #[test]
    fn projects_move_as_the_contract_says() {
        let rule = include_str!("../../../../../packages/contracts/src/sync/touches.ts");
        let line = rule
            .lines()
            .find(|line| line.starts_with("const PROJECTS = new Set"))
            .unwrap();
        let named: Vec<&str> = line.split('\'').skip(1).step_by(2).collect();
        assert_eq!(named, PROJECTS);
    }
}
