//! Collections read for a client (packages/runtime/src/read/queries/collections.ts): the members of each asked, as
//! objects, each part read saying where it begins, so the client knows how much it holds; and what moved in a thread
//! since a place, for one that no longer followed it. All read at one place in the workspace's order.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use althar_kit::js::compare_plain;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::{
    CollectionAsk, CollectionChanges, CollectionKey, CollectionNotFound, CollectionPlaceItem,
    CollectionRange, CollectionRangeRestarted, CollectionRead, CollectionSince, CollectionsRead,
    FeedObject, GoneObjectOf, ItemObject, ProjectObject, ThreadItem,
};
use rusqlite::Connection;

use crate::Reading;
use crate::calls::call_rows;
use crate::cards::{BoardRow, Cards, SETTLED_SHOWN};
use crate::feed;
use crate::home::projects_listed;
use crate::items::{Where, item_rows, item_shown, shown};
use crate::objects::{BY_RECORD, Moving, gone, items_moved, own_card, task_card};

/// How many members a page holds where the client says none (`COLLECTION_PAGE`).
const PAGE: i64 = 50;
/// How far a thread is caught up by what moved since a place, before its newest page is read instead (`CatchingUp`): the
/// changes looked through, of the thread and of its project, and the items made again.
const CHANGES: i64 = 5_000;
const ITEMS: usize = 200;

type Place = Vec<CollectionPlaceItem>;

/// A collection asked for: the newest page, one before a place, or what moved since one.
struct Ask<'a> {
    key: &'a CollectionKey,
    before: Option<&'a Place>,
    since: Option<&'a CollectionSince>,
    limit: Option<i64>,
}

impl<'a> From<&'a CollectionAsk> for Ask<'a> {
    fn from(ask: &'a CollectionAsk) -> Self {
        let (key, before, since, limit) = match ask {
            CollectionAsk::Plain(ask) => (&ask.key, None, None, ask.limit),
            CollectionAsk::Before(ask) => (&ask.key, Some(&ask.before), None, ask.limit),
            CollectionAsk::Since(ask) => (&ask.key, None, Some(&ask.since), ask.limit),
        };
        Self {
            key,
            before,
            since,
            limit,
        }
    }
}

/// Every collection asked, in order, at one place in the workspace's order.
pub fn collections(
    connection: &Connection,
    reading: &Reading,
    asks: &[CollectionAsk],
) -> Result<CollectionsRead, ReadError> {
    let (at, positions) = feed::standing_now(connection, &reading.instance)?;
    let reader = Reader {
        connection,
        reading,
        at,
        cards: Cards::new(connection, &reading.instance)?,
    };
    let collections = asks.iter().map(|ask| reader.read(&Ask::from(ask)));
    Ok(CollectionsRead {
        cursor: at,
        positions,
        collections: collections.collect::<Result<_, _>>()?,
        extra: Default::default(),
    })
}

/// A thread's project and the version of its conversation: what a cleared view or an undo moves.
struct Thread {
    project_id: String,
    version: i64,
}

/// Two places in one order (`comparePlaces`).
fn compare_places(a: &[CollectionPlaceItem], b: &[CollectionPlaceItem]) -> Ordering {
    use CollectionPlaceItem::{Number, Text};
    for terms in a.iter().zip(b) {
        let order = match terms {
            (Number(x), Number(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
            (Text(x), Text(y)) => compare_plain(x, y),
            // Text before numbers, where a newer workspace's place mixes them: an order all the same.
            (Text(_), Number(_)) => Ordering::Less,
            (Number(_), Text(_)) => Ordering::Greater,
        };
        if order.is_ne() {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

fn text(of: &str) -> CollectionPlaceItem {
    CollectionPlaceItem::Text(of.to_owned())
}

/// Where a card belongs among its project's: open, or settled (`collectionsOf`); none for one that shows nowhere.
fn place_of(object: &FeedObject, settled: bool) -> Option<Place> {
    let FeedObject::CardObject(card) = object else {
        return None;
    };
    let Some(task) = &card.task else {
        // A project's own card, by the project's id; a task's card with calls but no task its board shows is on no board.
        let own = card.id == card.project_id && !settled;
        return own.then(|| vec![text(""), text(&card.id)]);
    };
    if card.settled != settled || (task.artifact.is_some() && task.state != "open") {
        return None;
    }
    let time = match &task.settled_at {
        Some(at) if settled => at,
        _ => &task.created_at,
    };
    Some(vec![text(time), text(&card.id)])
}

fn not_found() -> CollectionRead {
    CollectionRead::CollectionNotFound(CollectionNotFound {
        tag: Default::default(),
        extra: Default::default(),
    })
}

struct Reader<'a> {
    connection: &'a Connection,
    reading: &'a Reading,
    at: i64,
    cards: Cards<'a>,
}

impl Reader<'_> {
    fn read(&self, ask: &Ask<'_>) -> Result<CollectionRead, ReadError> {
        // A kind read whole, asked what moved since a place: read whole, and said so.
        let whole = ask.since.map(|_| CollectionRangeRestarted::Whole);
        match ask.key {
            CollectionKey::Items(key) => match ask.since {
                None => self.items(&key.thread_id, ask, None),
                Some(since) => self.items_since(&key.thread_id, ask, since),
            },
            CollectionKey::Open(key) => self.open_cards(&key.project_id, ask, whole),
            CollectionKey::Settled(key) => self.settled_cards(&key.project_id, ask, whole),
            CollectionKey::Projects(_) => self.projects(whole),
        }
    }

    fn range(
        &self,
        members: Vec<FeedObject>,
        from: Option<Place>,
        log: Option<String>,
        restarted: Option<CollectionRangeRestarted>,
    ) -> CollectionRange {
        CollectionRange {
            tag: Default::default(),
            from,
            log,
            members,
            restarted,
            version: None,
            extra: Default::default(),
        }
    }

    fn thread(&self, thread_id: &str) -> Result<Option<Thread>, ReadError> {
        first(
            self.connection,
            "SELECT project_id, CASE kind WHEN 'coordinator' THEN revision ELSE conversation_version END AS version
        FROM threads WHERE id = ?1",
            [thread_id],
            |row| {
                Ok(Thread {
                    project_id: row.get(0)?,
                    version: row.get(1)?,
                })
            },
        )
    }

    fn item(&self, thread_id: &str, item: ThreadItem, id: String) -> FeedObject {
        FeedObject::ItemObject(ItemObject {
            at: self.at,
            id,
            item: Some(item),
            kind: Default::default(),
            thread_id: thread_id.to_owned(),
            extra: Default::default(),
        })
    }

    /// A thread's newest items, or those before a place, as its page reads them: a taken-back message takes no place.
    fn items(
        &self,
        thread_id: &str,
        ask: &Ask<'_>,
        restarted: Option<CollectionRangeRestarted>,
    ) -> Result<CollectionRead, ReadError> {
        let Some(thread) = self.thread(thread_id)? else {
            return Ok(not_found());
        };
        let before = match ask.before.and_then(|before| before.first()) {
            // A place is an item's sequence, a whole number: a part of one is before the next.
            Some(CollectionPlaceItem::Number(at)) => Some(at.ceil() as i64),
            _ => None,
        };
        let which = Where {
            before,
            limit: ask.limit.unwrap_or(PAGE),
            ..Where::default()
        };
        let (items, earlier) =
            item_rows(self.connection, &self.reading.instance, thread_id, &which)?;
        // Every item from the oldest read on, up to the newest or to the one asked before: the start, where none is earlier.
        let oldest = items.first().filter(|_| earlier);
        let from = oldest.map(|row| vec![CollectionPlaceItem::Number(row.sequence as f64)]);
        let mut members = Vec::with_capacity(items.len());
        for row in &items {
            if let Some(item) = shown(&self.cards, row)? {
                members.push(self.item(thread_id, item, row.id.clone()));
            }
        }
        let mut range = self.range(members, from, Some(thread.project_id), restarted);
        range.version = Some(thread.version);
        Ok(CollectionRead::CollectionRange(range))
    }

    /// What moved in a thread after a cursor, each item as it is now: by the thread's own changes and its project's that
    /// items stand for. Its newest page instead, and why, where that can't be told.
    fn items_since(
        &self,
        thread_id: &str,
        ask: &Ask<'_>,
        since: &CollectionSince,
    ) -> Result<CollectionRead, ReadError> {
        use CollectionRangeRestarted::{Ahead, Far, Unfilled, Version};
        let Some(thread) = self.thread(thread_id)? else {
            return Ok(not_found());
        };
        let again = |why| self.items(thread_id, ask, Some(why));
        if since.version != Some(thread.version) {
            return again(Version);
        }
        if since.cursor > self.at {
            return again(Ahead);
        }
        // What each change is of is kept from where the feed's history is filled back to: before it, nothing finds them by
        // thread.
        let unfilled: Option<i64> = first(
            self.connection,
            "SELECT unfilled_before FROM change_log_history",
            [],
            |row| row.get(0),
        )?;
        if unfilled.is_some_and(|before| since.cursor + 1 < before) {
            return again(Unfilled);
        }
        let own = rows(
            self.connection,
            "SELECT o.cursor, c.aggregate_type, c.aggregate_id, o.thread_id FROM change_log_of o JOIN change_log c ON c.cursor = o.cursor
        WHERE o.thread_id = ?1 AND o.cursor > ?2 AND o.cursor <= ?3
        ORDER BY o.cursor LIMIT ?4",
            (thread_id, since.cursor, self.at, CHANGES + 1),
            |row| {
                Ok(Moving {
                    aggregate_type: row.get(1)?,
                    aggregate_id: row.get(2)?,
                    thread_id: row.get(3)?,
                })
            },
        )?;
        let scanned: Option<i64> = first(
            self.connection,
            "SELECT count(*) AS count FROM (SELECT 1 FROM change_log WHERE project_id = ?1
          AND cursor > ?2 AND cursor <= ?3 LIMIT ?4)",
            (&thread.project_id, since.cursor, self.at, CHANGES + 1),
            |row| row.get(0),
        )?;
        if own.len() as i64 > CHANGES || scanned.unwrap_or(0) > CHANGES {
            return again(Far);
        }
        let records = rows(
            self.connection,
            "SELECT cursor, aggregate_type, aggregate_id FROM change_log
        WHERE project_id = ?1 AND cursor > ?2 AND cursor <= ?3
          AND aggregate_type IN (?4, ?5, ?6, ?7, ?8)
        ORDER BY cursor",
            rusqlite::params![
                thread.project_id,
                since.cursor,
                self.at,
                BY_RECORD[0],
                BY_RECORD[1],
                BY_RECORD[2],
                BY_RECORD[3],
                BY_RECORD[4]
            ],
            |row| {
                Ok(Moving {
                    aggregate_type: row.get(1)?,
                    aggregate_id: row.get(2)?,
                    thread_id: None,
                })
            },
        )?;
        let changes = latest(own.into_iter().chain(records));
        let mut ids: Vec<String> = Vec::new();
        let mut met: HashSet<String> = HashSet::new();
        let mut add = |id: String| {
            if met.insert(id.clone()) {
                ids.push(id);
            }
            met.len()
        };
        let found = items_moved(self.connection, &changes)?;
        for (change, moved) in changes.iter().zip(found) {
            if let Some(moved) = moved {
                for item in moved.into_iter().filter(|item| item.thread_id == thread_id) {
                    add(item.id);
                }
                continue;
            }
            // What isn't found cheaply for every watch is, for one thread: the items a session's model names, where their
            // turn kept none, and the messages waiting, which a session's state and a start that failed say are read or not.
            if change.aggregate_type == "thread_item" {
                add(change.aggregate_id.clone());
            }
            let session =
                (change.aggregate_type == "provider_session").then_some(&change.aggregate_id);
            let waiting: Vec<String> = rows(
                self.connection,
                "SELECT i.id FROM thread_items i
            LEFT JOIN turn_deliveries d ON d.id = i.delivery_id LEFT JOIN user_inputs u ON u.id = i.user_input_id
          WHERE i.thread_id = ?1 AND (u.state = 'queued'
            OR (i.provider_session_id = ?2 AND d.model IS NULL))",
                (thread_id, session),
                |row| row.get(0),
            )?;
            let mut count = 0;
            for id in waiting {
                count = add(id);
            }
            if count > ITEMS {
                break;
            }
        }
        if ids.len() > ITEMS {
            return again(Far);
        }
        let mut members = Vec::with_capacity(ids.len());
        for id in ids {
            // Gone where the thread keeps it for Althar alone, or has it no more.
            let instance = &self.reading.instance;
            members.push(
                match item_shown(self.connection, instance, &self.cards, thread_id, &id) {
                    Ok(Some(item)) => self.item(thread_id, item, id),
                    Ok(None) | Err(ReadError::NotFound { .. }) => {
                        gone(GoneObjectOf::Item, &id, self.at)
                    }
                    Err(error) => return Err(error),
                },
            );
        }
        Ok(CollectionRead::CollectionChanges(CollectionChanges {
            tag: Default::default(),
            log: Some(thread.project_id),
            members,
            version: Some(thread.version),
            extra: Default::default(),
        }))
    }

    fn has_project(&self, project_id: &str) -> Result<bool, ReadError> {
        let found = first(
            self.connection,
            "SELECT id FROM projects WHERE id = ?1",
            [project_id],
            |row| row.get::<_, String>(0),
        )?;
        Ok(found.is_some())
    }

    /// The cards of a project's tasks, in order, each with the calls it waits on.
    fn task_cards(
        &self,
        project_id: &str,
        tasks: &[BoardRow],
    ) -> Result<Vec<FeedObject>, ReadError> {
        let device_id = &self.reading.instance.device_id;
        let calls = call_rows(self.connection, Some(project_id))?;
        let card = |row: &BoardRow| {
            let card = self.cards.read(row)?.into_iter().next();
            Ok(task_card(
                device_id, project_id, &row.id, self.at, &calls, card,
            ))
        };
        tasks.iter().map(card).collect()
    }

    /// A project's open cards as its board reads them, its own first: read whole, as a board is.
    fn open_cards(
        &self,
        project_id: &str,
        ask: &Ask<'_>,
        restarted: Option<CollectionRangeRestarted>,
    ) -> Result<CollectionRead, ReadError> {
        if !self.has_project(project_id)? {
            return Ok(not_found());
        }
        // As the board reads its tasks: the open ones, an artifact's chat only while open, and the newest settled, which can
        // be ready again.
        let tasks = rows(
            self.connection,
            "SELECT k.id, k.state, k.created_at, k.settled_at, k.kept_at, v.view FROM tasks k
        LEFT JOIN board_card_views v ON v.task_id = k.id
        WHERE k.project_id = ?1
          AND (k.artifact_chat = 0 OR k.state = 'open')
          AND (k.state NOT IN ('done', 'abandoned') OR k.id IN (
            SELECT id FROM tasks WHERE project_id = ?1 AND state IN ('done', 'abandoned') AND artifact_chat = 0
            ORDER BY settled_at DESC, id DESC LIMIT ?2))
        ORDER BY k.created_at, k.id",
            (project_id, SETTLED_SHOWN),
            BoardRow::read,
        )?;
        let calls = call_rows(self.connection, Some(project_id))?;
        let mut members = vec![own_card(project_id, self.at, &calls)];
        members.extend(self.task_cards(project_id, &tasks)?);
        members.retain(|card| {
            place_of(card, false).is_some_and(|place| {
                ask.before
                    .is_none_or(|before| compare_places(&place, before).is_lt())
            })
        });
        let log = Some(project_id.to_owned());
        Ok(CollectionRead::CollectionRange(
            self.range(members, None, log, restarted),
        ))
    }

    /// A page of a project's settled cards, newest first, or those settled before a place: as the board pages them.
    fn settled_cards(
        &self,
        project_id: &str,
        ask: &Ask<'_>,
        restarted: Option<CollectionRangeRestarted>,
    ) -> Result<CollectionRead, ReadError> {
        if !self.has_project(project_id)? {
            return Ok(not_found());
        }
        let limit = ask.limit.unwrap_or(PAGE);
        let (time, id) = match ask.before.map(Vec::as_slice) {
            Some(
                [
                    CollectionPlaceItem::Text(time),
                    CollectionPlaceItem::Text(id),
                    ..,
                ],
            ) => (Some(time), Some(id)),
            _ => (None, None),
        };
        let mut tasks = rows(
            self.connection,
            "SELECT id, state, created_at, settled_at, kept_at, v.view FROM tasks
        LEFT JOIN board_card_views v ON v.task_id = tasks.id
        WHERE project_id = ?1 AND state IN ('done', 'abandoned') AND artifact_chat = 0
          AND (?2 IS NULL OR (coalesce(settled_at, created_at) < ?2 OR (coalesce(settled_at, created_at) = ?2 AND id < ?3)))
        ORDER BY coalesce(settled_at, created_at) DESC, id DESC LIMIT ?4",
            (project_id, time, id, limit + 1),
            BoardRow::read,
        )?;
        let more = tasks.len() as i64 > limit;
        tasks.truncate(usize::try_from(limit).unwrap_or(0));
        let oldest = tasks.last().filter(|_| more);
        let from = oldest.map(|task| {
            let time = task.settled_at.as_ref().unwrap_or(&task.created_at);
            vec![text(time), text(&task.id)]
        });
        let mut members = self.task_cards(project_id, &tasks)?;
        // One back at work is among the open cards, where its board shows it.
        members.retain(|card| place_of(card, true).is_some());
        let log = Some(project_id.to_owned());
        Ok(CollectionRead::CollectionRange(
            self.range(members, from, log, restarted),
        ))
    }

    /// The projects as listed, each with how many tasks it settled: read whole.
    fn projects(
        &self,
        restarted: Option<CollectionRangeRestarted>,
    ) -> Result<CollectionRead, ReadError> {
        let settled = settled_totals(self.connection)?;
        let projects = projects_listed(self.connection, self.reading)?;
        let members = projects.into_iter().map(|project| {
            FeedObject::ProjectObject(ProjectObject {
                at: self.at,
                id: project.id.clone(),
                kind: Default::default(),
                settled_total: settled.get(&project.id).copied().unwrap_or(0),
                project,
                extra: Default::default(),
            })
        });
        Ok(CollectionRead::CollectionRange(self.range(
            members.collect(),
            None,
            None,
            restarted,
        )))
    }
}

/// How many tasks each project settled, by its id.
pub fn settled_totals(connection: &Connection) -> Result<HashMap<String, i64>, ReadError> {
    let settled: Vec<(String, i64)> = rows(
        connection,
        "SELECT project_id, COUNT(*) AS total FROM tasks WHERE state IN ('done', 'abandoned') GROUP BY project_id",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(settled.into_iter().collect())
}

/// Each record once, as it stands now, where it was first met: an item a turn streamed into is looked up once, however
/// many times it moved.
fn latest(changes: impl Iterator<Item = Moving>) -> Vec<Moving> {
    let mut at = HashMap::new();
    let mut latest: Vec<Moving> = Vec::new();
    for change in changes {
        let key = (change.aggregate_type.clone(), change.aggregate_id.clone());
        match at.get(&key) {
            Some(&index) => latest[index] = change,
            None => {
                at.insert(key, latest.len());
                latest.push(change);
            }
        }
    }
    latest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_stand_in_one_order() {
        let number = |of: f64| CollectionPlaceItem::Number(of);
        let places = [
            vec![text(""), text("proj_1")],
            vec![text("a"), number(2.0)],
            vec![text("a"), number(10.0)],
            vec![text("a"), number(10.0), text("x")],
            vec![text("b")],
            vec![number(1.0)],
        ];
        for (at, a) in places.iter().enumerate() {
            for (other, b) in places.iter().enumerate() {
                assert_eq!(compare_places(a, b), at.cmp(&other), "{a:?} {b:?}");
            }
        }
    }
}
