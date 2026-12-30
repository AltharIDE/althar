//! What waits for a place among the agents at work, as a card says it (packages/runtime/src/workflow/busy/busy.ts, and
//! `queuedNow` and `placeOf`, packages/runtime/src/read/queries/{standing,kit}.ts): who holds the places now, and where a
//! task stands among its project's work that waits. No session runs here, so what holds a place is what the store says is
//! on its way.

pub mod queue;

use std::collections::HashSet;

use althar_kit::machine::at_once::{MOST, at_once_for};
use althar_kit::machine::size::Size;
use althar_rt_place::connections::connectivity::Connectivity;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;
use serde_json::{Value, json};

/// The setting that says how many, where the person did.
const KEY: &str = "agents_at_once";

/// Which of a task's agents.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Agent {
    pub task_id: String,
    /// Its reviewer, not its lead.
    pub review: bool,
    /// One of its lead's helpers, by its thread: a place of its own (ADR-087), never its lead's or its reviewer's.
    pub helper: Option<String>,
}

/// An agent on its way, as the store has it.
pub struct Holder {
    pub agent: Agent,
    /// The thread its agent is on.
    pub thread_id: Option<String>,
}

/// Who holds the places, and how many there are: read once for a read's cards.
pub struct Places {
    pub holders: Vec<Holder>,
    pub count: i64,
    pub online: bool,
    pub asides: HashSet<String>,
}

impl Places {
    /// The tasks with an agent of their own at work.
    fn working(&self) -> HashSet<&str> {
        let holders = self.holders.iter();
        holders.map(|holder| &*holder.agent.task_id).collect()
    }
}

/// The person's number as it is kept: only digits, held within what may be.
pub fn own(kept: &str) -> Option<i64> {
    let digits = !kept.is_empty() && kept.bytes().all(|byte| byte.is_ascii_digit());
    // One too long to read is more than the most.
    digits.then(|| kept.parse::<i64>().unwrap_or(MOST).clamp(1, MOST))
}

/// Read on `machine`.
pub fn places(
    connection: &Connection,
    machine: Size,
    connectivity: &Connectivity,
) -> Result<Places, ReadError> {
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
    let under = rows(
        connection,
        include_str!("../../sql/onItsWay.sql"),
        [],
        |row| {
            Ok(Holder {
                agent: Agent {
                    task_id: row.get(0)?,
                    review: row.get::<_, i64>(2)? == 1,
                    helper: row.get(3)?,
                },
                thread_id: row.get(1)?,
            })
        },
    )?;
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
        online: connectivity.is_online(),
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
        "offline": !places.online,
        "holders": holders,
    })))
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

/// Where a task stands in its project's order; none where it isn't in it. Within a project the order needs none of what other
/// projects have waiting: its own places keep their order among theirs.
pub fn place_of(
    connection: &Connection,
    places: &Places,
    project_id: &str,
    task_id: &str,
) -> Result<Option<Place>, ReadError> {
    let all = queue::waiters(connection, Some(project_id))?;
    let ranked = queue::rank(connection, &places.asides, all)?;
    let band = queue::band(&ranked, project_id, &places.working());
    let Some(at) = band.iter().position(|one| one.task_id == task_id) else {
        return Ok(None);
    };
    Ok(Some(Place {
        place: at + 1,
        continues: !band[at].line,
        reordered: queue::is_reordered(&band),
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
