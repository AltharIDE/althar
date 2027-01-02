//! A run's state (`runStates.ts`; docs/architecture/05, "Task and run lifecycle").

use althar_domain::{RUN_LIFECYCLE, RunState};

use super::Move;
use crate::ledger::{Set, WriteError, Writing};

/// A run, made in `state`, running or admitted, with what else `columns` holds. `by` names it for the log.
pub fn new_run(
    writing: &Writing<'_>,
    state: RunState,
    columns: Set,
    by: &str,
) -> Result<(), WriteError> {
    writing.make(&RUN_LIFECYCLE, "runs", state, columns, by)
}

/// Moves a run from wherever it stands: its new revision.
pub fn move_run(
    writing: &Writing<'_>,
    run_id: &str,
    run: Move<RunState>,
) -> Result<i64, WriteError> {
    writing.move_there(&RUN_LIFECYCLE, "runs", run_id, run)
}
