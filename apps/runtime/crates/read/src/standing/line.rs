//! What waits for a place among the agents at work, as a card says it (packages/runtime/src/workflow/busy/busy.ts, and
//! `queuedNow` and `placeOf`, packages/runtime/src/read/queries/{standing,kit}.ts): who holds the places now, and where a
//! task stands among its project's work that waits. No session runs here, so what holds a place is what the store says is
//! on its way.

use std::collections::{HashMap, HashSet};

use althar_kit::machine::at_once::{MOST, at_once_for};
use althar_kit::machine::size::Size;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;
use serde_json::{Value, json};

use super::runs::waiting;
use crate::json::{parse, text_or_none};

/// The setting that says how many, where the person did.
const KEY: &str = "agents_at_once";

/// Which of a task's agents.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Agent {
    task_id: String,
    review: bool,
    helper: Option<String>,
}

/// An agent on its way, as the store has it.
struct Holder {
    agent: Agent,
    thread_id: Option<String>,
}

/// Who holds the places, and how many there are: read once for a read's cards.
pub struct Places {
    holders: Vec<Holder>,
    count: i64,
    asides: HashSet<String>,
}

/// The person's number as it is kept: only digits, held within what may be.
pub fn own(kept: &str) -> Option<i64> {
    let digits = !kept.is_empty() && kept.bytes().all(|byte| byte.is_ascii_digit());
    // One too long to read is more than the most.
    digits.then(|| kept.parse::<i64>().unwrap_or(MOST).clamp(1, MOST))
}

/// Read on `machine`.
pub fn places(connection: &Connection, machine: Size) -> Result<Places, ReadError> {
    let asides: HashSet<String> = rows(
        connection,
        "SELECT id FROM tasks WHERE shelf = 'scratch'",
        [],
        |row| row.get(0),
    )?
    .into_iter()
    .collect();
    let own: Option<String> = first(
        connection,
        "SELECT value FROM settings WHERE key = ?1",
        [KEY],
        |row| row.get(0),
    )?;
    let own = own.as_deref().and_then(self::own);
    let under = rows(connection, include_str!("../sql/onItsWay.sql"), [], |row| {
        Ok(Holder {
            agent: Agent {
                task_id: row.get(0)?,
                review: row.get::<_, i64>(2)? == 1,
                helper: row.get(3)?,
            },
            thread_id: row.get(1)?,
        })
    })?;
    let mut holders: Vec<Holder> = Vec::new();
    for one in under {
        let agent = &one.agent;
        if !agent.review && agent.helper.is_none() && asides.contains(&agent.task_id) {
            continue;
        }
        match holders.iter_mut().find(|held| held.agent == *agent) {
            None => holders.push(one),
            Some(held) if held.thread_id.is_none() => *held = one,
            Some(_) => {}
        }
    }
    Ok(Places {
        holders,
        count: own.unwrap_or_else(|| at_once_for(machine).count),
        asides,
    })
}

/// What a task with work waiting says it waits for; none while one of its own agents is on its way.
pub fn queued(
    connection: &Connection,
    places: &Places,
    task_id: &str,
) -> Result<Option<Value>, ReadError> {
    if places
        .holders
        .iter()
        .any(|holder| holder.agent.task_id == task_id)
    {
        return Ok(None);
    }
    let mut holders = Vec::with_capacity(places.holders.len());
    for Holder { agent, thread_id } in &places.holders {
        let title: Option<String> = first(
            connection,
            "SELECT title FROM tasks WHERE id = ?1",
            [&agent.task_id],
            |row| row.get(0),
        )?;
        let role = match (&agent.helper, agent.review) {
            (Some(_), _) => "helper",
            (None, true) => "reviewer",
            (None, false) => "lead",
        };
        holders.push(json!({
            "taskId": agent.task_id,
            "title": title.unwrap_or_default(),
            "threadId": thread_id,
            "kept": false,
            "role": role,
            "reason": "starting",
            "running": [],
        }));
    }
    Ok(Some(json!({
        "busy": holders.len(),
        "atOnce": places.count,
        "configured": places.count,
        "offline": false,
        "holders": holders,
    })))
}

/// The order what waits gets a place in: by kind, then what is under way before the line, then the longest waiting.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Standing {
    rank: u8,
    tier: u8,
    at: String,
}

/// After every time there is, as they are written.
const LAST: &str = "\u{ffff}";

const PERSON: u8 = 0;
const WORK: u8 = 1;
const AUTOMATION: u8 = 3;

struct Waiter {
    task_id: String,
    review: bool,
    helper: bool,
    person: bool,
    fresh: bool,
    since: String,
}

/// Where a task stands among its project's work that waits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub place: usize,
    /// It is under way already, so not in the line of tasks no agent has worked on.
    pub continues: bool,
    /// The person changed the order.
    pub reordered: bool,
}

/// Everything of a project's that waits, in the order its sources give it. Within a project the order needs none of what
/// other projects have waiting: its own places keep their order among theirs.
fn waiters(
    connection: &Connection,
    places: &Places,
    project_id: &str,
) -> Result<Vec<Waiter>, ReadError> {
    let mut all = rows(
        connection,
        include_str!("../sql/waiters.sql"),
        [project_id],
        |row| {
            let kind: String = row.get(0)?;
            let (order, since) = match kind.as_str() {
                "step" => {
                    let (how, since) = waiting(row.get::<_, Option<String>>(4)?.as_deref());
                    let order = match how.as_str() {
                        "start" => "new",
                        "resume" | "answered" => "person",
                        _ => "underway",
                    };
                    // One that says no since waits from now: behind all that do.
                    (order.to_owned(), since.or_else(|| Some(LAST.to_owned())))
                }
                "round" => {
                    let kept = parse(&row.get::<_, Option<String>>(4)?.unwrap_or_default());
                    let since = text_or_none(&kept, "since").map(str::to_owned);
                    ("underway".to_owned(), since)
                }
                _ => (row.get(3)?, row.get(4)?),
            };
            Ok(Waiter {
                task_id: row.get(1)?,
                review: row.get::<_, i64>(2)? == 1,
                helper: row.get::<_, i64>(2)? == 2,
                person: order == "person",
                fresh: order == "new",
                since: since.unwrap_or_default(),
            })
        },
    )?;
    for one in &mut all {
        // An aside's lead starts at once, outside the task line.
        one.person |= !one.review && !one.helper && places.asides.contains(&one.task_id);
    }
    Ok(all)
}

/// Where a task stands in its project's order; none where it isn't in it.
pub fn place_of(
    connection: &Connection,
    places: &Places,
    project_id: &str,
    task_id: &str,
) -> Result<Option<Place>, ReadError> {
    let all = waiters(connection, places, project_id)?;
    let mut rows_of: HashMap<&str, (Option<String>, bool, bool)> = HashMap::new();
    for one in &all {
        if rows_of.contains_key(one.task_id.as_str()) {
            continue;
        }
        let row = first(
            connection,
            "SELECT k.line_at, NOT EXISTS (SELECT 1 FROM turn_deliveries d JOIN threads h ON h.id = d.thread_id
                      WHERE h.task_id = k.id AND d.delivered_at IS NOT NULL) AS untouched,
                    EXISTS (SELECT 1 FROM automation_occurrences o WHERE o.task_id = k.id AND o.state = 'running') AS automated
                  FROM tasks k WHERE k.id = ?1",
            [&one.task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        rows_of.insert(&one.task_id, row.unwrap_or_default());
    }
    struct Each<'a> {
        task_id: &'a str,
        line: bool,
        natural: Standing,
        /// Where the person put it, and whether it takes a place in the project's order.
        put: Option<String>,
        theirs: bool,
    }
    let each: Vec<Each<'_>> = (all.iter())
        .map(|one| {
            let row = rows_of
                .get(one.task_id.as_str())
                .cloned()
                .unwrap_or_default();
            let (line_at, untouched, automated) = row;
            let theirs = !one.person && !one.helper;
            let line = theirs && !one.review && untouched;
            let rank = match (one.person, automated) {
                (true, _) => PERSON,
                (false, true) => AUTOMATION,
                (false, false) => WORK,
            };
            // A person's own is asked as theirs, so never as new.
            let tier = u8::from(line || (one.fresh && !one.person));
            Each {
                task_id: &one.task_id,
                line,
                natural: Standing {
                    rank,
                    tier,
                    at: one.since.clone(),
                },
                put: line_at.filter(|_| theirs),
                theirs,
            }
        })
        .collect();
    // What the person put somewhere stands at its time as work under way does, in the places the project's work stands at.
    let mut standing: Vec<(Standing, usize)> =
        each.iter().map(|one| (one.natural.clone(), 0)).collect();
    if each.iter().any(|one| one.put.is_some()) {
        let mut ours: Vec<usize> = (0..each.len()).filter(|one| each[*one].theirs).collect();
        let mut places: Vec<Standing> = ours.iter().map(|one| each[*one].natural.clone()).collect();
        places.sort();
        let within = |one: usize| match &each[one].put {
            None => each[one].natural.clone(),
            Some(at) => Standing {
                rank: WORK,
                tier: 0,
                at: at.clone(),
            },
        };
        ours.sort_by_key(|one| (within(*one), each[*one].natural.clone()));
        for (nth, (one, place)) in ours.into_iter().zip(places).enumerate() {
            standing[one] = (place, nth);
        }
    }
    let mut order: Vec<usize> = (0..each.len()).collect();
    order.sort_by_key(|one| standing[*one].clone());
    let lined: HashSet<&str> =
        (each.iter().filter(|one| one.line).map(|one| one.task_id)).collect();
    let working: HashSet<&str> = (places.holders.iter())
        .map(|holder| holder.agent.task_id.as_str())
        .collect();
    let mut seen: HashSet<&str> = HashSet::new();
    let band: Vec<&Each<'_>> = (order.iter().map(|one| &each[*one]))
        .filter(|one| lined.contains(one.task_id) || !working.contains(one.task_id))
        .filter(|one| seen.insert(one.task_id))
        .collect();
    let Some(at) = band.iter().position(|one| one.task_id == task_id) else {
        return Ok(None);
    };
    let mut natural = band.clone();
    natural.sort_by(|a, b| a.natural.cmp(&b.natural));
    let reordered = (band.iter().zip(&natural)).any(|(a, b)| a.task_id != b.task_id);
    Ok(Some(Place {
        place: at + 1,
        continues: !lined.contains(task_id),
        reordered,
    }))
}

#[cfg(test)]
mod tests {
    use super::own;

    #[test]
    fn keeps_the_persons_number_within_what_may_be() {
        let kept = [
            "",
            "4",
            "0",
            "40",
            "4.5",
            " 4",
            "-1",
            "99999999999999999999",
        ];
        let read = kept.map(own);
        let all = [None, Some(4), Some(1), Some(16), None, None, None, Some(16)];
        assert_eq!(read, all);
    }
}
