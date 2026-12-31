//! What waits on the person (packages/contracts/src/attention/waiting.ts): the one rule the board, the workspace and
//! each project's dot count it by, from the tasks' cards and the calls that wait.

use std::collections::{HashMap, HashSet};

use althar_wire::generated::{BlockerStanding, ChangeSummary, HomeTask, TaskBlocker, TaskPhase};

use crate::calls::CallRow;

/// Whether a plan not started waits for a task that was abandoned (`blockerAbandoned`): it starts by itself no more, and
/// waits on the person instead.
pub fn blocker_abandoned(phase: TaskPhase, waits_for: Option<&[TaskBlocker]>) -> bool {
    matches!(phase, TaskPhase::Planned | TaskPhase::Held)
        && waits_for
            .unwrap_or_default()
            .iter()
            .any(|one| one.stands == BlockerStanding::Abandoned)
}

/// An aside, a chat on Scratch (`isAside`): off every count, but for a call of its that waits, and once it is settled.
fn is_aside(task: &HomeTask) -> bool {
    task.scratch == Some(true) && !matches!(task.phase, TaskPhase::Waiting | TaskPhase::Settled)
}

/// Whether a ready task is in its merge queue (`queuedToMerge`): its host is at work on it, not the person.
fn queued_to_merge(task: &HomeTask) -> bool {
    let queued =
        |change: &ChangeSummary| change.state.as_str() == "open" && change.queued == Some(true);
    task.phase == TaskPhase::Ready && task.change.as_ref().is_some_and(queued)
}

/// The calls that stand for what waits on the person (`standingCalls`): a task that waits on several shows its oldest,
/// once, and the calls no waiting task holds each stand alone.
fn standing_calls<'a>(tasks: &[&HomeTask], calls: &[&'a CallRow]) -> Vec<&'a CallRow> {
    let waiting: HashSet<&str> = tasks
        .iter()
        .filter(|task| matches!(task.phase, TaskPhase::Waiting | TaskPhase::Stopped))
        .map(|task| task.task_id.as_str())
        .collect();
    let mut oldest: HashMap<&str, &CallRow> = HashMap::new();
    let held = |call: &'a CallRow| call.task_id.as_deref().filter(|id| waiting.contains(id));
    for call in calls {
        let Some(task_id) = held(call) else { continue };
        let first = oldest.entry(task_id).or_insert(call);
        if call.created_at < first.created_at {
            *first = call;
        }
    }
    let stands = |call: &&&'a CallRow| {
        held(call).is_none_or(|id| oldest.get(id).is_some_and(|first| first.id == call.id))
    };
    calls.iter().filter(stands).copied().collect()
}

/// Where what waits on the person stands, each thing once (`waitingOn`), as far as it is counted or said.
pub struct WaitingOn<'a> {
    /// How many tasks wait on a call of the person's.
    pub waiting: usize,
    /// Tasks that wait on nothing but issues their lead drafted, or changes it proposed to their issue.
    pub issues: Vec<&'a HomeTask>,
    /// How many calls no waiting task holds: a coordinator's questions, a held plan's.
    pub alone: usize,
    /// Work ready for the person: every ready task, but one its host is merging.
    pub ready: Vec<&'a HomeTask>,
    /// Plans that wait for a task that was abandoned.
    pub abandoned: Vec<&'a HomeTask>,
}

impl WaitingOn<'_> {
    /// How many things that is, each once (`waitingCount`).
    pub fn count(&self) -> usize {
        self.waiting + self.issues.len() + self.alone + self.ready.len() + self.abandoned.len()
    }
}

/// Where each task waits on the person, if it does, from its card and the calls that wait. A task said to wait whose call isn't
/// read yet counts for nothing.
pub fn waiting_on<'a>(
    tasks: impl IntoIterator<Item = &'a HomeTask>,
    calls: &[&CallRow],
) -> WaitingOn<'a> {
    let shown: Vec<&HomeTask> = tasks.into_iter().filter(|task| !is_aside(task)).collect();
    let standing = standing_calls(&shown, calls);
    let held: HashSet<&str> = standing
        .iter()
        .filter_map(|call| call.task_id.as_deref())
        .collect();
    let holds = |task: &HomeTask| held.contains(task.task_id.as_str());
    let waits: Vec<&HomeTask> = (shown.iter().copied())
        .filter(|task| {
            task.phase == TaskPhase::Waiting || (task.phase == TaskPhase::Stopped && holds(task))
        })
        .collect();
    let asked = |task: &HomeTask| {
        task.issues
            .as_ref()
            .is_some_and(|issues| issues.drafts + issues.changes > 0)
    };
    let folded: HashSet<&str> = waits.iter().map(|task| task.task_id.as_str()).collect();
    let of = |is: &dyn Fn(&HomeTask) -> bool| -> Vec<&'a HomeTask> {
        shown.iter().copied().filter(|task| is(task)).collect()
    };
    let alone = standing.iter().filter(|call| {
        !call
            .task_id
            .as_deref()
            .is_some_and(|id| folded.contains(id))
    });
    WaitingOn {
        waiting: waits.iter().filter(|task| holds(task)).count(),
        alone: alone.count(),
        ready: of(&|task| task.phase == TaskPhase::Ready && !queued_to_merge(task)),
        abandoned: of(&|task| blocker_abandoned(task.phase, task.waits_for.as_deref())),
        issues: (waits.iter().copied())
            .filter(|task| !holds(task) && asked(task))
            .collect(),
    }
}

/// How many things wait on the person, each once: the tasks that wait on a call or on issues to file, the calls no such task
/// holds, the tasks ready for them, and the plans waiting for a task that was abandoned.
pub fn waiting_count(tasks: &[&HomeTask], calls: &[&CallRow]) -> usize {
    waiting_on(tasks.iter().copied(), calls).count()
}

/// How many things wait on the person in each project, by its id, as its board counts them (`waitingIn`).
pub fn waiting_in<'a>(tasks: &'a [HomeTask], calls: &'a [CallRow]) -> HashMap<&'a str, usize> {
    let mut projects: HashMap<&str, (Vec<&HomeTask>, Vec<&CallRow>)> = HashMap::new();
    for task in tasks {
        projects.entry(&task.project_id).or_default().0.push(task);
    }
    for call in calls {
        projects.entry(&call.project_id).or_default().1.push(call);
    }
    projects
        .into_iter()
        .map(|(id, (tasks, calls))| (id, waiting_count(&tasks, &calls)))
        .collect()
}
