//! What waits for a place, in the order it gets one (`rank`, packages/runtime/src/workflow/busy/busy.ts; ADR-037, ADR-049,
//! ADR-065): first what the person did, then the work of tasks under way, then each project's line, and an automation's run
//! last; within each, what waited longest first, or as the person put a project's tasks.

use std::collections::{HashMap, HashSet};

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;

use super::Agent;
use super::at_work::is_chatting;
use super::minding::{Minds, Standings};
use super::on_workers::{Placed, placed_on, worker_of};
use crate::json::{parse, text_or_none};
use crate::standing::runs::waiting;

/// After every time there is, as they are written.
const LAST: &str = "\u{ffff}";

/// The rank of work whose task's place freed while it waited: between what the person did and all else.
const OWED: u8 = 1;

/// Where work that waits stands: what the person did, which starts at once; the work of a task already under way; new work;
/// and last, an automation's run, every step of it (ADR-061).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Person,
    Underway,
    New,
    Automation,
}

impl Order {
    /// Work under way and new work stand in one band, Up next's (ADR-065).
    pub fn rank(self) -> u8 {
        match self {
            Self::Person => 0,
            Self::Underway | Self::New => 2,
            Self::Automation => 3,
        }
    }
}

/// What of a task waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waits {
    /// A step of its run, by its attempt.
    Step,
    /// The person's answer to its agent, by what was asked.
    Answer,
    /// A round on a conflict, by its resolution.
    Round,
    /// A turn of its agent, by the thread it is on.
    Turn,
}

/// Something waiting for a place: its task's agent, where it stands, and since when.
#[derive(Clone, Debug)]
pub struct Waiter {
    pub waits: Waits,
    /// Which, by its id.
    pub id: String,
    pub project_id: String,
    pub agent: Agent,
    pub order: Order,
    /// How a step starts once it has its place, where it is one.
    pub how: Option<String>,
    pub since: String,
    /// The session that waits to give a turn, which only what runs here knows: none for one a restart left on its thread.
    pub session_id: Option<String>,
    /// The worker it is given its place on; none on this computer, or while it has none.
    pub worker: Option<String>,
}

/// Where something waiting stands: by its rank, within it work under way before new work, then a time.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Standing {
    rank: u8,
    tier: u8,
    pub at: String,
}

/// Something waiting, where it stands.
#[derive(Clone, Debug)]
pub struct Ranked {
    pub waiter: Waiter,
    /// Where it stands by its task: an automation's run's is an automation's, unless the person did it.
    pub order: Order,
    /// In its project's line: nothing of its task has had an agent yet.
    pub line: bool,
    /// The person put its task somewhere in Up next.
    pub placed: bool,
    pub standing: Standing,
    /// Where it would stand had nobody moved anything.
    pub natural: Standing,
}

/// A task in a project's Up next.
pub struct InBand<'a> {
    pub task_id: &'a str,
    /// No agent has worked on it yet.
    pub line: bool,
    pub standing: &'a Standing,
    /// Where it would stand had nobody moved anything.
    pub natural: &'a Standing,
}

/// Everything that waits, a project's or, without one, all there is, in the order its sources give it. A turn a running
/// session waits to give is known here, and one on a thread with a session waits for nothing else.
pub fn waiters(
    connection: &Connection,
    minds: &dyn Minds,
    project: Option<&str>,
) -> Result<Vec<Waiter>, ReadError> {
    let sessions = minds.sessions();
    let mut all = kept(connection, project)?;
    all.retain(|one| {
        one.waits != Waits::Turn || sessions.iter().all(|session| session.thread_id != one.id)
    });
    let turns = minds.turns().into_iter();
    all.extend(turns.filter(|one| project.is_none_or(|project| one.project_id == project)));
    Ok(all)
}

/// What waits as the store has it.
fn kept(connection: &Connection, project: Option<&str>) -> Result<Vec<Waiter>, ReadError> {
    const OF_PROJECT: &str = include_str!("../../sql/waiters.sql");
    let sql = match project {
        Some(_) => OF_PROJECT.to_owned(),
        None => OF_PROJECT.replace("k.project_id = ?1", "?1 IS NULL"),
    };
    rows(connection, &sql, [project], |row| {
        let kind: String = row.get(0)?;
        let kept: Option<String> = row.get(4)?;
        let mut starts = None;
        let (waits, order, since) = match kind.as_str() {
            "step" => {
                let (how, since) = waiting(kept.as_deref());
                let order = match how.as_str() {
                    "start" => Order::New,
                    "resume" | "answered" => Order::Person,
                    _ => Order::Underway,
                };
                starts = Some(how);
                // One that says no since waits from now: behind all that do.
                (Waits::Step, order, since.or_else(|| Some(LAST.to_owned())))
            }
            "round" => {
                let kept = parse(&kept.unwrap_or_default());
                let since = text_or_none(&kept, "since").map(str::to_owned);
                (Waits::Round, Order::Underway, since)
            }
            kind => {
                let order = match row.get::<_, String>(3)?.as_str() {
                    "person" => Order::Person,
                    "new" => Order::New,
                    _ => Order::Underway,
                };
                let waits = match kind {
                    "answer" => Waits::Answer,
                    _ => Waits::Turn,
                };
                (waits, order, kept)
            }
        };
        let (whose, id): (i64, String) = (row.get(2)?, row.get(5)?);
        Ok(Waiter {
            waits,
            agent: Agent {
                task_id: row.get(1)?,
                review: whose == 1,
                helper: (whose == 2).then(|| id.clone()),
            },
            id,
            project_id: row.get(6)?,
            order,
            how: starts,
            since: since.unwrap_or_default(),
            session_id: None,
            worker: None,
        })
    })
}

/// What a task's place in the order goes by.
#[derive(Clone, Default)]
struct Task {
    /// Where the person put it in Up next.
    line_at: Option<String>,
    /// No turn of any of its agents reached one.
    untouched: bool,
    automated: bool,
}

fn tasks_of(connection: &Connection, all: &[Waiter]) -> Result<HashMap<String, Task>, ReadError> {
    let mut tasks: HashMap<String, Task> = HashMap::new();
    for one in all {
        let task_id = &one.agent.task_id;
        if tasks.contains_key(task_id) {
            continue;
        }
        let task = first(
            connection,
            "SELECT k.line_at, NOT EXISTS (SELECT 1 FROM turn_deliveries d JOIN threads h ON h.id = d.thread_id
                      WHERE h.task_id = k.id AND d.delivered_at IS NOT NULL) AS untouched,
                    EXISTS (SELECT 1 FROM automation_occurrences o WHERE o.task_id = k.id AND o.state = 'running') AS automated
                  FROM tasks k WHERE k.id = ?1",
            [task_id],
            |row| {
                Ok(Task {
                    line_at: row.get(0)?,
                    untouched: row.get(1)?,
                    automated: row.get(2)?,
                })
            },
        )?;
        tasks.insert(task_id.clone(), task.unwrap_or_default());
    }
    Ok(tasks)
}

/// What waits, in the order it starts. A project the person put in an order of their own stands in that order, in the places
/// its work stands at by default, so other projects' work keeps where it stood.
pub fn rank(
    connection: &Connection,
    asides: &HashSet<String>,
    standings: &Standings,
    all: Vec<Waiter>,
) -> Result<Vec<Ranked>, ReadError> {
    let tasks = tasks_of(connection, &all)?;
    // Where what waits runs, read only where a task is owed a place: it is owed it only where its agent held it.
    let placed = match standings.owed.is_empty() {
        true => Placed::new(),
        false => placed_on(connection, all.iter().map(|one| one.agent.task_id.as_str()))?,
    };
    /// One of them, with where the person put it, and whether it takes a place in its project's order.
    struct Each {
        ranked: Ranked,
        put: Option<String>,
        theirs: bool,
        nth: usize,
    }
    let each = |waiter: Waiter| {
        let agent = &waiter.agent;
        let task = tasks.get(&agent.task_id).cloned().unwrap_or_default();
        // An aside's lead starts at once, outside the task line, as does what of a task the person started anyway.
        let at_once = is_chatting(agent, asides) || standings.anyway.contains(&agent.task_id);
        let asked = if at_once { Order::Person } else { waiter.order };
        let owed = || {
            let runs = worker_of(agent, &placed).map(str::to_owned);
            (standings.owed.get(&agent.task_id)).is_some_and(|owed| owed.contains(&runs))
        };
        let owes = asked != Order::Person && owed();
        let theirs = asked != Order::Person && agent.helper.is_none();
        let line = theirs && !agent.review && task.untouched;
        let order = match asked {
            Order::Person => Order::Person,
            _ if task.automated => Order::Automation,
            order => order,
        };
        let natural = Standing {
            // Owed its task's place, it stands before all but what the person did.
            rank: if owes { OWED } else { order.rank() },
            tier: u8::from(line || asked == Order::New),
            at: waiter.since.clone(),
        };
        let put = task.line_at.filter(|_| theirs);
        Each {
            ranked: Ranked {
                order,
                line,
                placed: put.is_some(),
                standing: natural.clone(),
                natural,
                waiter,
            },
            put,
            theirs: theirs && !owes,
            nth: 0,
        }
    };
    let mut each: Vec<Each> = all.into_iter().map(each).collect();
    let mut projects: HashMap<String, Vec<usize>> = HashMap::new();
    for (at, one) in each.iter().enumerate().filter(|(_, one)| one.theirs) {
        let project = one.ranked.waiter.project_id.clone();
        projects.entry(project).or_default().push(at);
    }
    // What the person put somewhere stands at its time as work under way does, in the places the project's work stands at.
    for mut ours in projects.into_values() {
        if ours.iter().all(|one| each[*one].put.is_none()) {
            continue;
        }
        let natural = |one: &usize| each[*one].ranked.natural.clone();
        let mut places: Vec<Standing> = ours.iter().map(natural).collect();
        places.sort();
        ours.sort_by_cached_key(|one| {
            let within = match &each[*one].put {
                None => natural(one),
                Some(at) => Standing {
                    rank: Order::Underway.rank(),
                    tier: 0,
                    at: at.clone(),
                },
            };
            (within, natural(one))
        });
        for (nth, (one, place)) in ours.into_iter().zip(places).enumerate() {
            each[one].ranked.standing = place;
            each[one].nth = nth;
        }
    }
    each.sort_by(|a, b| {
        let standing = a.ranked.standing.cmp(&b.ranked.standing);
        standing.then(a.nth.cmp(&b.nth))
    });
    Ok(each.into_iter().map(|one| one.ranked).collect())
}

/// A project's work that waits, each task once: its tasks under way none of whose agents is at work, and its line.
pub fn band<'a>(
    ranked: &'a [Ranked],
    project_id: &str,
    working: &HashSet<&str>,
) -> Vec<InBand<'a>> {
    let ours = || {
        let ours = (ranked.iter()).filter(|one| one.waiter.project_id == project_id);
        ours.map(|one| (one.waiter.agent.task_id.as_str(), one))
    };
    let lined: HashSet<&str> = (ours().filter(|(_, one)| one.line))
        .map(|(task_id, _)| task_id)
        .collect();
    let mut seen: HashSet<&str> = HashSet::new();
    ours()
        .filter(|(task_id, _)| lined.contains(task_id) || !working.contains(task_id))
        .filter(|(task_id, _)| seen.insert(task_id))
        .map(|(task_id, one)| InBand {
            task_id,
            line: lined.contains(task_id),
            standing: &one.standing,
            natural: &one.natural,
        })
        .collect()
}

/// Whether the person changed the order of a project's work that waits.
pub fn is_reordered(band: &[InBand<'_>]) -> bool {
    let mut natural: Vec<&InBand<'_>> = band.iter().collect();
    natural.sort_by(|a, b| a.natural.cmp(b.natural));
    (band.iter().zip(&natural)).any(|(a, b)| a.task_id != b.task_id)
}
