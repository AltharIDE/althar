//! Where a task stands (`shared/tasks/taskStatus.ts`), as its card on the board, its line on the home and its header in
//! its own view all say it: one reading, from what its card says, so none of them says a task waits on the person
//! while another says it runs.

use althar_contract::{BlockerStanding, TaskBlocker, TaskPhase};

use super::blockers::{Waiting, open_blockers};

/// Where a running task stands, on its card.
// kit: foundations/TaskStatus once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TaskStatus {
    Running,
    /// Something in it waits on you.
    Yours,
    Done,
    /// Held for a usage limit.
    Paused,
    /// Waits for a free agent.
    Queued,
    Stopped,
}

/// What of a task's card says where it stands. Each `Option` that says "something" is `Some` where the TS's is not null.
#[derive(Clone, Debug, Default)]
pub struct Standing<'a> {
    pub phase: Option<TaskPhase>,
    /// How many calls of its wait on the person.
    pub calls: u32,
    /// Waiting for a free agent: every one this machine runs at once is busy.
    pub queued: bool,
    /// Held for an agent's usage limit, until it resets.
    pub waits: bool,
    /// Held for an agent's connection, until it is back.
    pub reconnects: bool,
    /// Started Local, waiting for its checkout.
    pub waits_for_checkout: bool,
    /// Accepted, in its branch's merge queue.
    pub in_merge_queue: bool,
    /// Its folder coming back from its branch, set up again.
    pub folder: Option<&'a str>,
    /// The tasks its plan waits for.
    pub waits_for: Option<&'a [TaskBlocker]>,
}

/// Its status: waiting on the person first; then held for a limit or the connection; then waiting its turn for an agent;
/// then by its phase, but while its folder comes back. A plan counting down, or held, is under way, never stopped.
pub fn task_status_of(task: &Standing<'_>) -> TaskStatus {
    if task.phase == Some(TaskPhase::Waiting) || task.calls > 0 {
        return TaskStatus::Yours;
    }
    if task.waits || task.reconnects {
        return TaskStatus::Paused;
    }
    if task.queued || task.waits_for_checkout {
        return TaskStatus::Queued;
    }
    if task.folder == Some("returning") {
        return TaskStatus::Running;
    }
    // Its plan waits for other tasks: after them, as one waiting for an agent is; the person's once one was abandoned.
    let after = open_blockers(Waiting {
        phase: task.phase,
        waits_for: task.waits_for,
    });
    if !after.is_empty() {
        return if after
            .iter()
            .any(|one| one.stands == BlockerStanding::Abandoned)
        {
            TaskStatus::Yours
        } else {
            TaskStatus::Queued
        };
    }
    match task.phase {
        Some(TaskPhase::Ready) => {
            if task.in_merge_queue {
                TaskStatus::Running
            } else {
                TaskStatus::Yours
            }
        }
        Some(TaskPhase::Kept) => TaskStatus::Paused,
        Some(TaskPhase::Settled) => TaskStatus::Done,
        Some(TaskPhase::Stopped) => TaskStatus::Stopped,
        _ => TaskStatus::Running,
    }
}
