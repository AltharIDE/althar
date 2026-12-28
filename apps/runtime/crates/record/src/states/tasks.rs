//! A task's state (`taskStates.ts`; docs/architecture/05, "Task and run lifecycle"). A command the lifecycle refuses, as
//! abandoning a merged task, still refuses before it moves anything (`Lifecycle::transition`).

use althar_domain::{TASK_LIFECYCLE, TaskState};

use super::{Move, MoveFrom};
use crate::ledger::{Set, WriteError, Writing};

/// A task, made in `state`, a draft or open, with what else `columns` holds. `by` names it for the log.
pub fn new_task(
    writing: &Writing<'_>,
    state: TaskState,
    columns: Set,
    by: &str,
) -> Result<(), WriteError> {
    writing.make(&TASK_LIFECYCLE, "tasks", state, columns, by)
}

/// Moves a task from wherever it stands: its new revision.
pub fn move_task(
    writing: &Writing<'_>,
    task_id: &str,
    task: Move<TaskState>,
) -> Result<i64, WriteError> {
    writing.move_there(&TASK_LIFECYCLE, "tasks", task_id, task)
}

/// Moves a task only from where it may stand, as a move decided on what was read before work that takes a while: its new
/// revision, or none where it stands elsewhere or isn't there.
pub fn move_task_from(
    writing: &Writing<'_>,
    task_id: &str,
    MoveFrom { from, edge }: MoveFrom<'_, TaskState>,
) -> Result<Option<i64>, WriteError> {
    writing.move_row(&TASK_LIFECYCLE, "tasks", task_id, Some(from), edge)
}
