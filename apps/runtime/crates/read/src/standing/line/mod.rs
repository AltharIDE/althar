//! What waits for a place among the agents at work, as a card says it (packages/runtime/src/workflow/busy/busy.ts, and
//! `queuedNow` and `placeOf`, packages/runtime/src/read/queries/{standing,kit}.ts): who holds the places now, and where a
//! task stands among its project's work that waits. Who is at work is
//! read in [`at_work`], with what only memory knows ([`minding`]), and what waits in [`queue`].

pub mod at_work;
pub mod minding;
pub mod on_workers;
pub mod queue;

use std::collections::HashSet;

use althar_kit::machine::at_once::{MOST, at_once_for};
use althar_kit::machine::size::Size;
use althar_rt_store::ReadError;
use althar_rt_store::live::LeftShown;
use althar_rt_store::reads::first;
use althar_wire::generated::{BackgroundCommand, BackgroundCommandEnded};
use rusqlite::Connection;
use serde_json::{Value, json};

use self::at_work::Holder;
use self::minding::{Capacity, Minding, Session};
use self::on_workers::{Placed, enrolled_name, loads};

/// The setting that says how many, where the person did.
pub const KEY: &str = "agents_at_once";

/// Which of a task's agents.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Agent {
    pub task_id: String,
    /// Its reviewer, not its lead.
    pub review: bool,
    /// One of its lead's helpers, by its thread: a place of its own (ADR-087), never its lead's or its reviewer's.
    pub helper: Option<String>,
}

impl Agent {
    /// Its task's lead: neither its reviewer nor a helper.
    pub fn is_lead(&self) -> bool {
        !self.review && self.helper.is_none()
    }
}

/// Who holds the places, and how many there are: read once for a read's cards.
pub struct Places {
    pub holders: Vec<Holder>,
    /// The person's number, else what this machine is good for.
    pub configured: i64,
    /// How many may work for now, and why fewer.
    pub capacity: Capacity,
    pub online: bool,
    pub asides: HashSet<String>,
    /// The sessions on tasks' threads.
    pub sessions: Vec<Session>,
    /// Which of the holders' tasks their plans placed on a worker, and on which.
    pub placed: Placed,
    minding: Minding,
}

impl Places {
    /// Read with `on_their_way` as it was before anything of the store was read.
    pub fn read(
        connection: &Connection,
        machine: Size,
        minding: &Minding,
        on_their_way: Vec<Agent>,
    ) -> Result<Self, ReadError> {
        let minds = minding.now();
        let asides = at_work::asides(connection)?;
        let configured = configured(connection, machine)?;
        let (holders, sessions, placed) =
            at_work::holders(connection, minds, &on_their_way, &asides)?;
        Ok(Self {
            holders,
            sessions,
            placed,
            capacity: minds.capacity(configured),
            configured,
            online: minds.is_online(),
            asides,
            minding: minding.clone(),
        })
    }

    /// Whether a task's next pull request is on its way, which Althar opens by itself.
    pub fn opens_next(&self, task_id: &str) -> bool {
        self.minding.opens_next(task_id)
    }

    /// Those at work on this computer: what runs on a worker takes none of its places.
    pub fn here(&self) -> impl Iterator<Item = &Holder> {
        (self.holders.iter()).filter(|holder| holder.worker_id.is_none())
    }

    /// The tasks with an agent of their own at work.
    pub fn working(&self) -> HashSet<&str> {
        let holders = self.holders.iter().filter(|holder| !holder.is_kept());
        holders.map(|holder| &*holder.agent.task_id).collect()
    }
}

/// The person's number as it is kept: only digits, held within what may be.
pub fn own(kept: &str) -> Option<i64> {
    let digits = !kept.is_empty() && kept.bytes().all(|byte| byte.is_ascii_digit());
    // One too long to read is more than the most.
    digits.then(|| kept.parse::<i64>().unwrap_or(MOST).clamp(1, MOST))
}

/// How many agents may work at once on `machine`, as the person has it: their own number, else the machine's.
pub fn configured(connection: &Connection, machine: Size) -> Result<i64, ReadError> {
    let kept = "SELECT value FROM settings WHERE key = ?1";
    let kept: Option<String> = first(connection, kept, [KEY], |row| row.get(0))?;
    let own = kept.as_deref().and_then(own);
    Ok(own.unwrap_or_else(|| at_once_for(machine).count))
}

/// Read on `machine`, with what `minding` knows.
pub fn places(
    connection: &Connection,
    machine: Size,
    minding: &Minding,
) -> Result<Places, ReadError> {
    Places::read(connection, machine, minding, minding.now().on_their_way())
}

/// What a task with work waiting says it waits for; none while one of its own agents is on its way or in a turn.
pub fn queued(
    connection: &Connection,
    places: &Places,
    task_id: &str,
) -> Result<Option<Value>, ReadError> {
    if places.working().contains(task_id) {
        return Ok(None);
    }
    let sessions = &places.sessions;
    // Waiting for its worker, it waits for as many tasks at work there as the worker's own number.
    let worker = places.minding.now().waits_for_worker(task_id);
    let mut holders = Vec::with_capacity(places.holders.len());
    let theirs = (places.holders.iter()).filter(|holder| holder.worker_id == worker);
    for holder in theirs {
        let agent = &holder.agent;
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
        let on = (holder.thread_id.as_deref())
            .and_then(|thread| sessions.iter().find(|session| session.thread_id == thread));
        let running: Vec<BackgroundCommand> = match on.filter(|_| holder.is_kept()) {
            Some(on) => (on.left.iter().filter(|left| left.ended.is_none()))
                .map(left_running)
                .collect(),
            None => Vec::new(),
        };
        let mut said = json!({
            "taskId": agent.task_id,
            "title": title.unwrap_or_default(),
            "threadId": holder.thread_id,
            "kept": holder.is_kept(),
            "role": role,
            "reason": holder.reason.as_str(),
        });
        if let Some(on) = on {
            said["agentId"] = on.of.as_str().into();
        }
        said["running"] = json!(running);
        holders.push(said);
    }
    let mut queued = json!({
        "busy": holders.len(),
        "atOnce": places.capacity.count,
        "configured": places.configured,
        "offline": !places.online,
        "holders": holders,
    });
    if let Some(worker) = worker {
        let loads = loads(connection, &places.minding, &places.holders)?;
        let load = loads.get(&worker);
        let there: HashSet<&str> = (places.holders.iter())
            .filter(|holder| holder.worker_id.as_deref() == Some(&*worker))
            .map(|holder| holder.agent.task_id.as_str())
            .collect();
        queued["busy"] = load.map_or(there.len(), |load| load.running.len()).into();
        queued["atOnce"] = load.map_or(1, |load| load.at_once.count).into();
        queued["worker"] = enrolled_name(places.minding.workers(), &worker).into();
    } else if let Some(why) = places.minding.now().held_back(task_id) {
        queued["held"] = why.as_str().into();
    }
    Ok(Some(queued))
}

/// A command an agent left running, as a client is told of it.
pub fn left_running(left: &LeftShown) -> BackgroundCommand {
    BackgroundCommand {
        command: left.command.clone(),
        ended: (left.ended.as_ref()).map(|(at, code)| BackgroundCommandEnded {
            at: at.clone(),
            code: code.map(|code| (code as f64).into()),
            extra: Default::default(),
        }),
        id: left.id.clone(),
        label: Some(left.label.clone()),
        name: left.name.clone(),
        started_at: left.started_at.clone(),
        url: left.url.clone(),
        extra: Default::default(),
    }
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
    let all = queue::waiters(connection, places.minding.now(), Some(project_id))?;
    let ranked = queue::rank(
        connection,
        &places.asides,
        &places.minding.now().standings(),
        all,
    )?;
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
