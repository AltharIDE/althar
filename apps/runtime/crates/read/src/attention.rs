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

/// How many things wait on the person, each once (`waitingCount(waitingOn(tasks, calls))`): the tasks that wait on a call
/// or on issues to file, the calls no such task holds, the tasks ready for them, and the plans waiting for a task that
/// was abandoned.
pub fn waiting_count(tasks: &[&HomeTask], calls: &[&CallRow]) -> usize {
    let shown: Vec<&HomeTask> = tasks
        .iter()
        .copied()
        .filter(|task| !is_aside(task))
        .collect();
    let standing = standing_calls(&shown, calls);
    let held: HashSet<&str> = standing
        .iter()
        .filter_map(|call| call.task_id.as_deref())
        .collect();
    let holds = |task: &HomeTask| held.contains(task.task_id.as_str());
    // Tasks that wait: on a call that stands for them, on issues, or on one not read yet, which counts for nothing.
    let waits: HashSet<&str> = shown
        .iter()
        .filter(|task| {
            task.phase == TaskPhase::Waiting || (task.phase == TaskPhase::Stopped && holds(task))
        })
        .map(|task| task.task_id.as_str())
        .collect();
    let asked = |task: &HomeTask| {
        task.issues
            .as_ref()
            .is_some_and(|issues| issues.drafts + issues.changes > 0)
    };
    let counted = shown.iter().filter(|task| {
        let waiting = waits.contains(task.task_id.as_str()) && (holds(task) || asked(task));
        let ready = task.phase == TaskPhase::Ready && !queued_to_merge(task);
        waiting || ready || blocker_abandoned(task.phase, task.waits_for.as_deref())
    });
    let alone = standing
        .iter()
        .filter(|call| !call.task_id.as_deref().is_some_and(|id| waits.contains(id)));
    counted.count() + alone.count()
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
