//! Which lane of the board each task and call goes in (ADR-065). Up next: what goes on by itself with no agent at work
//! on it now, in the order it will. First what waits for a free agent, in the one order Althar gives places in: a task
//! under way whose next turn waits, which continues, and a task started that waits before any agent has worked on it,
//! whatever its kind (a change with a plan, a quick task, a review), the person's order where they gave one, else what
//! continues first; then a plan waiting to start, on its countdown or held, which starts where the person moves it
//! among them; stopped work waits beside those plans with Resume; then work under way paused for a usage limit or the
//! connection, which waits for no agent's place but its own. Running: work an agent is on, or whose checks Althar sees
//! through. Needs you: a task that waits on a call of yours, once, as one card that says the call; a call no task on
//! the board waits on (the coordinator's own question, or one for a task held up next); a task that waits on issues its
//! lead drafted, or changes to its issue, for the person; and work ready for the person, a task that isn't a change and
//! finished among it until they settle it. Which task waits on the person, and how, is `waiting_on`'s (the contract's),
//! the one rule the home, the edge, the tabs and the runtime's Dock badge count by too. Settled: what is done, most
//! recent first; and, behind a tab of its own beside it, what the person kept for later, the latest kept first.
//!
//! A task only drafted, before its plan is proposed, is on neither lane: it shows once its plan comes, as its card in
//! the coordinator's thread does.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use althar_contract::{BoardCall, BoardSnapshot, BoardTask, HeardBoardCall, TaskPhase};

use crate::data::merges::as_merging;
use crate::shared::tasks::waiting::{Placed, blocker_abandoned, is_aside, waiting_on};

/// A task as the lanes hold it: the board's, the same one in every lane it is read from.
pub type Task = Arc<BoardTask>;

/// A task that waits on the person, with the call it waits on: the oldest, where it has several. One whose call isn't
/// read yet isn't among them.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub task: Task,
    pub call: BoardCall,
}

/// A task started that waits for a free agent before any agent has worked on it, whatever its kind: it is in its
/// project's line, up next.
pub fn starts_when_free(task: &BoardTask) -> bool {
    task.phase == TaskPhase::Running && task.in_line == Some(true) && task.queued.is_some()
}

/// A task under way, none of its agents at work, whose next turn waits for a free agent: it continues, up next ahead of
/// the line.
pub fn continues_when_free(task: &BoardTask) -> bool {
    task.phase == TaskPhase::Running && task.continues == Some(true) && task.queued.is_some()
}

/// A task under way held for a usage limit or the connection, none of its agents at work: paused, up next after what
/// waits for an agent.
pub fn paused_up_next(task: &BoardTask) -> bool {
    task.phase == TaskPhase::Running && task.continues == Some(true) && task.queued.is_none()
}

/// Up next though it is under way or started: it goes on by itself, and no agent of it is at work.
pub fn waits_up_next(task: &BoardTask) -> bool {
    starts_when_free(task) || (task.phase == TaskPhase::Running && task.continues == Some(true))
}

/// Where in Up next or Running a task stands: what continues, the line, what is paused, or Running.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Continuing,
    Line,
    Paused,
    Running,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Lanes {
    /// Chats on Scratch (a task is a conversation plus parts, "Asides"): off the lanes, the latest first, unless a call
    /// of theirs waits on the person, which Needs you shows.
    pub scratch: Vec<Task>,
    /// Up next in order: what waits for a free agent, what continues and the line in the one order places are given
    /// in; then plans on their countdown, then those held; then what is paused.
    pub next: Vec<Task>,
    /// How many of `next`'s first `continuing + free` continue when an agent is free.
    pub continuing: usize,
    /// How many of them start when an agent is free: the project's line.
    pub free: usize,
    /// How many of `next`, at its end, are paused for a usage limit or the connection.
    pub paused: usize,
    /// How many wait up next, as its head counts them.
    pub up_next: usize,
    /// The line is in an order the person gave it, not the oldest first.
    pub reordered: bool,
    /// Running's cards: what is under way.
    pub running: Vec<Task>,
    /// How many have an agent on them, or checks Althar sees through: Running's count, which leaves out what waits.
    pub at_work: usize,
    /// Tasks that wait on a call of the person's, each once, with its call.
    pub waiting: Vec<Waiting>,
    /// Tasks that wait on nothing but issues their lead drafted, or changes to their issue, for the person to file or
    /// apply.
    pub issues: Vec<Task>,
    /// Stopped tasks held Up next for Resume, the latest stopped first; outside Needs you. Those folded into another
    /// task are rows.
    pub stopped: Vec<Task>,
    /// Calls no task on the board waits on: the coordinator's questions, and a held plan's.
    pub calls: Vec<BoardCall>,
    /// Work ready for the person: the home lists these too.
    pub ready: Vec<Task>,
    /// Plans that wait for a task that was abandoned (tasks wait for their blockers): out of Up next, the person's in
    /// Needs you.
    pub abandoned: Vec<Task>,
    /// Finished tasks that aren't changes, which the person kept for later: out of Needs you, the latest kept first.
    pub kept: Vec<Task>,
    /// The most recently settled the board has loaded; `settled_total` is how many there are in all.
    pub settled: Vec<Task>,
    pub settled_total: f64,
}

/// The group a task belongs in now; none where it is in neither Up next's waiting groups nor Running.
fn group_of(task: &BoardTask) -> Option<Group> {
    if continues_when_free(task) {
        Some(Group::Continuing)
    } else if starts_when_free(task) {
        Some(Group::Line)
    } else if paused_up_next(task) {
        Some(Group::Paused)
    } else {
        (task.phase == TaskPhase::Running).then_some(Group::Running)
    }
}

/// Text that may be missing, what is missing last (the renderer's `?? '\u{ffff}'`).
fn missing_last(a: Option<&str>, b: Option<&str>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// When a paused task can go on: a usage limit's reset, the soonest first; the connection, whenever it is back, after
/// them; last, one started Local that waits for its checkout, under a divider of its own (ADR-091).
fn back_at(a: &BoardTask, b: &BoardTask) -> Ordering {
    let until = |task: &BoardTask| task.waits.as_ref().map(|waits| waits.until.clone());
    a.waits_for_checkout
        .is_some()
        .cmp(&b.waits_for_checkout.is_some())
        .then_with(|| missing_last(until(a).as_deref(), until(b).as_deref()))
}

struct Laid {
    next: Vec<Task>,
    continuing: usize,
    free: usize,
    paused: usize,
    up_next: usize,
    reordered: bool,
    running: Vec<Task>,
}

/// Up next follows admission order. Running and paused keep their own order.
fn laid(tasks: Vec<Task>, plans: Vec<Task>) -> Laid {
    let (mut continuing, mut line, mut paused, mut running) = (vec![], vec![], vec![], vec![]);
    for task in tasks {
        match group_of(&task) {
            Some(Group::Continuing) => continuing.push(task),
            Some(Group::Line) => line.push(task),
            Some(Group::Paused) => paused.push(task),
            Some(Group::Running) => running.push(task),
            None => {}
        }
    }
    let (continues, free) = (continuing.len(), line.len());
    let mut waiting: Vec<Task> = continuing.into_iter().chain(line).collect();
    waiting.sort_by(|a, b| {
        let place = |task: &BoardTask| task.place.unwrap_or(i64::MAX);
        place(a)
            .cmp(&place(b))
            .then_with(|| a.created_at.cmp(&b.created_at))
    });
    paused.sort_by(|a, b| back_at(a, b));
    Laid {
        continuing: continues,
        free,
        paused: paused.len(),
        up_next: waiting.len() + paused.len() + plans.len(),
        reordered: waiting.iter().any(|task| task.reordered == Some(true)),
        next: waiting.into_iter().chain(plans).chain(paused).collect(),
        running,
    }
}

/// The calls of a board this client knows the kind of: one a newer workspace sends of a kind it doesn't is left out,
/// as nothing here can say it.
pub fn calls_of(board: &BoardSnapshot) -> Vec<BoardCall> {
    board
        .calls
        .iter()
        .filter_map(|call| match call {
            HeardBoardCall::BoardCall(call) => Some(call.clone()),
            _ => None,
        })
        .collect()
}

/// The lanes, with each ready task in `merging` at work, merging or in its merge queue, until it settles; of those,
/// the tasks in `queuing` are going into their merge queue, in it from just after the press.
pub fn lanes_of(
    board: &BoardSnapshot,
    merging: &HashSet<String>,
    queuing: &HashSet<String>,
) -> Lanes {
    lanes_over(
        &board.tasks,
        &calls_of(board),
        board.settled_total.into(),
        merging,
        queuing,
    )
}

/// The lanes over a board's tasks and calls, however they are held: a project's, or Home's across the projects.
pub fn lanes_over(
    tasks: &[BoardTask],
    calls: &[BoardCall],
    settled_total: f64,
    merging: &HashSet<String>,
    queuing: &HashSet<String>,
) -> Lanes {
    let all = as_merging(tasks, merging, queuing);
    // An artifact's own chat is never an aside (ADR-104): in Running while it works, in Needs you while it asks the
    // person, on no lane otherwise.
    let every: Vec<Task> = all
        .into_iter()
        .filter(|task| {
            task.artifact.is_none() || matches!(task.phase, TaskPhase::Running | TaskPhase::Waiting)
        })
        .map(Arc::new)
        .collect();
    // A chat stays off the lanes, but for a call of its that waits on the person, and once it is settled.
    let aside = |task: &Task| is_aside(task) && task.artifact.is_none();
    let mut scratch: Vec<Task> = every.iter().filter(|task| aside(task)).cloned().collect();
    let tasks: Vec<Task> = every.iter().filter(|task| !aside(task)).cloned().collect();
    let of = |phases: &[TaskPhase]| -> Vec<Task> {
        tasks
            .iter()
            .filter(|task| phases.contains(&task.phase))
            .cloned()
            .collect()
    };
    let waits = waiting_on(&tasks, calls, &HashSet::new());
    let mut stopped = waits.stopped;
    let stopped_at = |task: &Task| task.stopped.as_ref().and_then(|stopped| stopped.at.clone());
    stopped.sort_by(|a, b| {
        stopped_at(b)
            .unwrap_or_default()
            .cmp(&stopped_at(a).unwrap_or_default())
    });
    let mut plans: Vec<Task> = of(&[TaskPhase::Planned, TaskPhase::Held])
        .into_iter()
        .filter(|task| !blocker_abandoned(task))
        .collect();
    let starts_at = |task: &Task| task.plan.as_ref().and_then(|plan| plan.starts_at.clone());
    plans.sort_by(|a, b| missing_last(starts_at(a).as_deref(), starts_at(b).as_deref()));
    // One whose call isn't read yet has nothing to say: it stays under way until it is.
    let unread = waits.unread.iter().map(|task| {
        let mut task = BoardTask::clone(task);
        task.phase = TaskPhase::Running;
        Arc::new(task)
    });
    let arranged = laid(
        of(&[TaskPhase::Running])
            .into_iter()
            .chain(unread)
            .collect(),
        plans,
    );
    // By their latest exchange, the latest first; one with nothing said yet, by when it began.
    let said_at = |task: &Task| {
        task.latest
            .as_ref()
            .map_or_else(|| task.created_at.clone(), |latest| latest.at.clone())
    };
    scratch.sort_by_key(|task| std::cmp::Reverse(said_at(task)));
    let mut kept = of(&[TaskPhase::Kept]);
    kept.sort_by(|a, b| {
        b.kept_at
            .clone()
            .unwrap_or_default()
            .cmp(&a.kept_at.clone().unwrap_or_default())
    });
    let mut settled = of(&[TaskPhase::Settled]);
    settled.sort_by(|a, b| {
        b.settled_at
            .clone()
            .unwrap_or_default()
            .cmp(&a.settled_at.clone().unwrap_or_default())
    });
    Lanes {
        scratch,
        next: arranged.next,
        continuing: arranged.continuing,
        free: arranged.free,
        paused: arranged.paused,
        // Every stopped task the lane holds, a folded one's quiet row too: its count is what it shows, collapsed or
        // not.
        up_next: arranged.up_next + stopped.len(),
        reordered: arranged.reordered,
        at_work: arranged.running.len(),
        running: arranged.running,
        waiting: waits
            .waiting
            .into_iter()
            .map(|(task, call)| Waiting { task, call })
            .collect(),
        issues: waits.issues,
        stopped,
        calls: waits.calls,
        ready: waits.ready,
        abandoned: waits.abandoned,
        kept,
        settled,
        settled_total,
    }
}

/// The orders Running can be in, as the person picks one: the oldest first, as the board has it, or by where each
/// stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RunningOrder {
    #[default]
    Oldest,
    Status,
}

/// How many cards are in Needs you: what waits on the person, each once (the contract's `waitingCount`).
pub fn yours_of(lanes: &Lanes) -> usize {
    lanes.waiting.len()
        + lanes.issues.len()
        + lanes.calls.len()
        + lanes.ready.len()
        + lanes.abandoned.len()
}

/// A task with the project it is in, as Home holds it (the contract's `HomeTask`).
pub trait InProject: Placed + Clone {
    fn project_id(&self) -> &str;
}

/// What waits on the person in each project, as its board counts it: the same lanes, over the home's tasks and calls,
/// which are the same cards. A project's dot, the switcher and Elsewhere take it, so none of them lights where a
/// board's Needs you is empty, or stays dark where it isn't (the contract's `waitingIn`). `calls` each with its
/// project's id.
pub fn yours_by_project<T: InProject>(
    tasks: &[T],
    calls: &[(String, BoardCall)],
    merging: &HashSet<String>,
) -> HashMap<String, usize> {
    let mut projects: HashMap<&str, (Vec<T>, Vec<BoardCall>)> = HashMap::new();
    for task in tasks {
        projects
            .entry(task.project_id())
            .or_default()
            .0
            .push(task.clone());
    }
    for (project_id, call) in calls {
        projects.entry(project_id).or_default().1.push(call.clone());
    }
    projects
        .into_iter()
        .map(|(project_id, (tasks, calls))| {
            (
                project_id.to_owned(),
                waiting_on(&tasks, &calls, merging).count(),
            )
        })
        .collect()
}

/// The moves the runtime is asked for, in turn, as the person puts a row of Up next at `to`, from 0, among the others:
/// what waits for a place first, then the plans. Every row above one that waits waits too, so a plan left above a row
/// put below it starts, at its place, the row going first to its place among what waits and each such plan then before
/// it, top down. A plan put among what waits, or at the head of the plans, starts there; one put further down among
/// the plans moves nothing: they stand by when they start, and hold no place until then.
pub fn moves_in_line(
    waiting: &[String],
    plans: &[String],
    id: &str,
    to: f64,
) -> Vec<(String, usize)> {
    let others: Vec<&String> = waiting
        .iter()
        .chain(plans)
        .filter(|one| one.as_str() != id)
        .collect();
    let at = if to.is_nan() {
        0
    } else {
        (to.floor().max(0.) as usize).min(others.len())
    };
    let waits: HashSet<&str> = waiting
        .iter()
        .map(String::as_str)
        .filter(|one| *one != id)
        .collect();
    if !waiting.iter().any(|one| one == id) {
        return if at <= waits.len() {
            vec![(id.to_owned(), at)]
        } else {
            vec![]
        };
    }
    let order: Vec<&str> = others[..at]
        .iter()
        .map(|one| one.as_str())
        .chain([id])
        .chain(others[at..].iter().map(|one| one.as_str()))
        .collect();
    let starting: Vec<&str> = order[..at]
        .iter()
        .copied()
        .filter(|one| !waits.contains(one))
        .collect();
    if starting.is_empty() {
        return vec![(id.to_owned(), at)];
    }
    // Its place among what waits now, then each plan above it at its own, counting what waits and what started before
    // it.
    let mut lined = waits.clone();
    let mut moves = vec![(
        id.to_owned(),
        order[..at]
            .iter()
            .filter(|one| waits.contains(*one))
            .count(),
    )];
    lined.insert(id);
    for plan in starting {
        let before = order.iter().position(|one| *one == plan).unwrap_or(0);
        moves.push((
            plan.to_owned(),
            order[..before]
                .iter()
                .filter(|one| lined.contains(*one) && **one != id)
                .count(),
        ));
        lined.insert(plan);
    }
    moves
}
