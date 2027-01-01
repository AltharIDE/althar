//! The agents that run on the workspace's workers, as the places have them (`occupiedOn`, `workerTaken` and `workers`,
//! packages/runtime/src/workflow/busy/busy.ts; packages/runtime/src/kit/machine/workerAtOnce.ts). A task whose accepted plan
//! placed it on a worker runs its lead there, and its lead's helpers with it: they take none of this computer's places, and only
//! that worker's own number holds them back. Its reviewer runs here.

use std::collections::{HashMap, HashSet};

use althar_kit::machine::at_once::{AtOnce, at_once_for};
use althar_kit::machine::size::Size;
use althar_rt_sessions::worker_wait::{Named, WorkerSystem, worker_name};
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_rt_workers::enrolled::{Resume, WorkersHere};
use althar_rt_workers::runs::said::{Capacity, Platform};
use rusqlite::Connection;
use serde_json::Value;

use super::at_work::Holder;
use super::minding::Minding;
use super::{Agent, own};

/// The settings key a worker's own number is kept under, before its id; none is kept for its default.
const KEY: &str = "agents_at_once:";
/// The memory left for a worker's system, in MiB.
const MEMORY_KEPT_MIB: i64 = 4 * 1024;

/// The setting a worker's own number is kept under.
pub fn at_once_key(worker_id: &str) -> String {
    format!("{KEY}{worker_id}")
}

/// The person's own number for each of the workspace's workers that has one, by the worker.
pub fn own_numbers(connection: &Connection) -> Result<HashMap<String, i64>, ReadError> {
    let kept = "SELECT key, value FROM settings WHERE key LIKE 'agents_at_once:%'";
    let kept: Vec<(String, String)> =
        rows(connection, kept, [], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let number =
        |(key, value): (String, String)| Some((key.strip_prefix(KEY)?.to_owned(), own(&value)?));
    Ok(kept.into_iter().filter_map(number).collect())
}

/// The workspace's worker each task's accepted plan placed it on, by task; one on this computer isn't in it.
pub type Placed = HashMap<String, String>;

/// Which of these tasks are placed on a worker, and on which.
pub fn placed_on<'a>(
    connection: &Connection,
    tasks: impl IntoIterator<Item = &'a str>,
) -> Result<Placed, ReadError> {
    let tasks: HashSet<&str> = tasks.into_iter().collect();
    if tasks.is_empty() {
        return Ok(Placed::new());
    }
    let asked = Value::from(tasks.into_iter().collect::<Vec<_>>()).to_string();
    let placed = rows(
        connection,
        "SELECT k.id, (
            SELECT json_extract(tp.parameters, '$.workerId') FROM task_plans tp WHERE tp.task_id = k.id
              AND tp.state = 'accepted' ORDER BY tp.decided_at DESC, tp.rowid DESC LIMIT 1
          ) FROM tasks k WHERE k.id IN (SELECT value FROM json_each(?1))",
        [asked],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
    )?;
    let placed = placed.into_iter();
    Ok(placed
        .filter_map(|(task, worker)| Some((task, worker?)))
        .collect())
}

/// The worker an agent runs on: a task's lead, and its lead's helpers, where its plan placed it; its reviewer, here.
pub fn worker_of<'a>(agent: &Agent, placed: &'a Placed) -> Option<&'a str> {
    match agent.review {
        true => None,
        false => placed.get(&agent.task_id).map(String::as_str),
    }
}

/// A worker as the queue reads it.
#[derive(Clone, Debug, Default)]
pub struct Seat {
    pub is_side_by_side: bool,
    /// Told to update: it runs nothing until it says how that went.
    pub is_updating: bool,
    /// Asked to update and not yet told, as something there keeps it from being told: it updates before its next task, so a live
    /// session or a lead returning to a folder it ran in can go on while new tasks wait.
    pub is_update_asked: bool,
    /// Tasks that ran there before, including those whose shared folders are still open.
    pub joining: HashSet<String>,
    /// Of an older release, the task whose folder it holds; none within where it is busy with none.
    pub holds: Option<Option<String>>,
    capacity: Option<Capacity>,
    /// The most memory it has said free since this workspace started.
    seen_free_mib: i64,
    own: Option<i64>,
}

/// How many tasks a worker runs at once, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerAtOnce {
    pub count: i64,
    /// The person's own number; none where they left the default.
    pub own: Option<i64>,
    pub machine: AtOnce,
}

/// A worker's default and what it came from: its cores, and all the memory its runs may use. One that doesn't say its memory in
/// all has it worked out from the most it has said free, as though that were all of it but what is kept for its system: never
/// from the tasks counted there, so a burst of starts against one report stops at it. One that says nothing of itself takes one.
fn default_of(capacity: Option<&Capacity>, seen_free_mib: i64) -> AtOnce {
    let Some(capacity) = capacity else {
        return AtOnce {
            count: 1,
            cores: 0,
            memory: 0,
        };
    };
    let free = || seen_free_mib.max(capacity.free_memory_mib.into()) + MEMORY_KEPT_MIB;
    let memory = capacity.total_memory_mib.map_or_else(free, i64::from);
    at_once_for(Size {
        cores: capacity.cpu_cores as usize,
        memory: memory.unsigned_abs() << 20,
    })
}

impl Seat {
    /// Its number: its own, else its default; one for an older release.
    pub fn at_once(&self) -> WorkerAtOnce {
        let (own, machine) = match self.is_side_by_side {
            true => (
                self.own,
                default_of(self.capacity.as_ref(), self.seen_free_mib),
            ),
            false => (Some(1), default_of(None, 0)),
        };
        WorkerAtOnce {
            count: own.unwrap_or(machine.count),
            own,
            machine,
        }
    }

    /// Whether a task waits for its update: `live` is a turn of an agent whose session there is still open.
    pub fn waits_for_update(&self, task_id: &str, live: bool) -> bool {
        self.is_updating || (self.is_update_asked && !live && !self.joining.contains(task_id))
    }
}

/// The workspace's workers as the queue reads them, by id, for the tasks that ask for a place there.
pub fn seats(
    connection: &Connection,
    minding: &Minding,
    asking: &[&str],
) -> Result<HashMap<String, Seat>, ReadError> {
    let workers = minding.workers();
    let enrolled = workers.enrolled().unwrap_or_default();
    if enrolled.is_empty() {
        return Ok(HashMap::new());
    }
    let two = |sql: &str, given: Value| {
        rows(connection, sql, [given.to_string()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
    };
    // Only the folders of tasks asking for a place, and only while an update is pending.
    let pending = (enrolled.iter()).any(|one| one.is_side_by_side() && one.is_update_pending());
    let folders = match pending && !asking.is_empty() {
        true => two(
            "SELECT id, task_id FROM folders WHERE access = 'write' AND task_id IN (SELECT value FROM json_each(?1))",
            asking.into(),
        )?,
        false => Vec::new(),
    };
    // An older worker holds a single task's folder.
    let held: Vec<&str> = (enrolled.iter())
        .filter(|one| !one.is_side_by_side() && one.is_busy())
        .filter_map(|one| one.folder_id.as_deref())
        .collect();
    let tasks: HashMap<String, String> = match held.is_empty() {
        true => HashMap::new(),
        false => two(
            "SELECT id, task_id FROM folders WHERE id IN (SELECT value FROM json_each(?1))",
            held.into(),
        )?
        .into_iter()
        .collect(),
    };
    let own_numbers = own_numbers(connection)?;
    let seat = |one: &althar_rt_workers::enrolled::Enrolled| {
        let is_side_by_side = one.is_side_by_side();
        let is_update_asked = one.is_connected() && one.is_update_pending();
        let capacity = one.live.as_ref().and_then(|live| live.capacity.clone());
        let free = capacity.as_ref().map(|said| said.free_memory_mib.into());
        let joins = |folder: &str| workers.resume_of(&one.worker_id, folder) == Some(Resume::Ready);
        let joining = folders.iter().filter(|(folder, _)| joins(folder));
        Seat {
            is_side_by_side,
            is_updating: one.is_updating() && !is_update_asked,
            joining: match is_update_asked && is_side_by_side {
                true => joining.map(|(_, task)| task.clone()).collect(),
                false => HashSet::new(),
            },
            is_update_asked,
            holds: (!is_side_by_side && one.is_busy())
                .then(|| tasks.get(one.folder_id.as_deref()?).cloned()),
            seen_free_mib: minding.most_free(&one.worker_id, free),
            capacity,
            own: own_numbers.get(&one.worker_id).copied(),
        }
    };
    let seats = enrolled.iter();
    Ok(seats
        .map(|one| (one.worker_id.clone(), seat(one)))
        .collect())
}

/// Who is at work, as a decision or a read has it, with where each runs.
pub struct OnWorkers<'a> {
    pub placed: &'a Placed,
    /// The tasks whose leads are starting on each worker.
    pub claims: &'a HashMap<String, HashSet<String>>,
}

impl OnWorkers<'_> {
    /// The tasks with an agent at work on a worker, or a lead starting there, each once.
    pub fn tasks_on<'a>(
        &'a self,
        worker_id: &str,
        at: impl IntoIterator<Item = &'a Agent>,
    ) -> Vec<&'a str> {
        let at = at.into_iter();
        let works = at.filter(|agent| worker_of(agent, self.placed) == Some(worker_id));
        let works = works.map(|agent| agent.task_id.as_str());
        let claims = self.claims.get(worker_id).into_iter().flatten();
        let mut tasks: Vec<&str> = Vec::new();
        for task in works.chain(claims.map(String::as_str)) {
            if !tasks.contains(&task) {
                tasks.push(task);
            }
        }
        tasks
    }

    /// Whether a worker has no room for a task now. One that runs tasks side by side: it updates, or as many other tasks are at
    /// work or starting there as its number, while nothing of this task is. An older release: another task's agent is at work
    /// there, another's lead is starting there, or it holds another's folder, or says it is busy with none, while nothing of this
    /// task is at work or starting there.
    pub fn is_taken<'a>(
        &'a self,
        worker_id: &str,
        task_id: &str,
        at: impl IntoIterator<Item = &'a Agent>,
        seats: &HashMap<String, Seat>,
        live: bool,
    ) -> bool {
        let there = self.tasks_on(worker_id, at);
        let here = there.contains(&task_id);
        let seat = seats.get(worker_id);
        if let Some(seat) = seat.filter(|seat| seat.is_side_by_side) {
            return match here {
                true => seat.is_updating,
                false => {
                    seat.waits_for_update(task_id, live)
                        || there.len() as i64 >= seat.at_once().count
                }
            };
        }
        if there.iter().any(|one| *one != task_id) {
            return true;
        }
        match seat.and_then(|seat| seat.holds.as_ref()) {
            None => false,
            Some(None) => !here,
            Some(Some(holds)) => holds != task_id,
        }
    }

    /// Another task a worker taken from this one runs, as far as it is known.
    pub fn taken_by<'a>(
        &'a self,
        worker_id: &str,
        task_id: &str,
        at: impl IntoIterator<Item = &'a Agent>,
        seats: &HashMap<String, Seat>,
    ) -> Option<String> {
        let there = self.tasks_on(worker_id, at);
        let other = there.into_iter().find(|one| *one != task_id);
        other.map(str::to_owned).or_else(|| {
            let holds = seats.get(worker_id)?.holds.clone().flatten();
            holds.filter(|holds| holds != task_id)
        })
    }
}

/// How busy a worker is, by its own number.
#[derive(Clone, Debug, PartialEq)]
pub struct Load {
    /// The tasks whose agents are at work there now.
    pub running: Vec<String>,
    pub at_once: WorkerAtOnce,
    pub is_side_by_side: bool,
    /// It takes no more now: as many at work there as its number, or it updates; an older release, one at work or held.
    pub is_full: bool,
    /// It updates, and takes nothing till it is back.
    pub is_updating: bool,
    /// Of an older release, the task whose folder it holds; none within where it is busy with none.
    pub holds: Option<Option<String>>,
}

/// How busy each of the workspace's workers is, by its id.
pub fn loads(
    connection: &Connection,
    minding: &Minding,
    holders: &[Holder],
) -> Result<HashMap<String, Load>, ReadError> {
    let seats = seats(connection, minding, &[])?;
    if seats.is_empty() {
        return Ok(HashMap::new());
    }
    // Where each runs is on it already.
    let on = holders.iter();
    let placed = on
        .filter_map(|one| Some((one.agent.task_id.clone(), one.worker_id.clone()?)))
        .collect();
    let claims = minding.now().claims();
    let on = OnWorkers {
        placed: &placed,
        claims: &claims,
    };
    let load = |(worker_id, seat): (String, Seat)| {
        let at = holders.iter().map(|one| &one.agent);
        let running = on.tasks_on(&worker_id, at);
        let running: Vec<String> = running.into_iter().map(str::to_owned).collect();
        let at_once = seat.at_once();
        let is_full = match seat.is_side_by_side {
            true => {
                seat.is_updating || seat.is_update_asked || running.len() as i64 >= at_once.count
            }
            false => !running.is_empty() || seat.holds.is_some(),
        };
        let load = Load {
            running,
            at_once,
            is_side_by_side: seat.is_side_by_side,
            is_full,
            is_updating: seat.is_updating,
            holds: seat.holds,
        };
        (worker_id, load)
    };
    Ok(seats.into_iter().map(load).collect())
}

/// What a worker said it runs on.
pub fn system_of(capacity: Option<&Capacity>) -> Option<WorkerSystem> {
    capacity.map(|said| match said.platform {
        Platform::Linux => WorkerSystem::Linux,
        Platform::Macos => WorkerSystem::Mac,
        Platform::Windows => WorkerSystem::Windows,
    })
}

/// A worker the workspace enrolled as the window names it: as the person added it, else by its system and the end of its id.
pub fn enrolled_name(workers: &dyn WorkersHere, worker_id: &str) -> String {
    let enrolled = workers.enrolled().unwrap_or_default();
    let one = enrolled.iter().find(|one| one.worker_id == worker_id);
    let capacity = one.and_then(|one| one.live.as_ref()?.capacity.as_ref());
    let named = Named {
        enrolled: one.and_then(|one| one.name.as_deref()),
        listed: None,
        system: system_of(capacity),
    };
    worker_name(worker_id, named)
}
