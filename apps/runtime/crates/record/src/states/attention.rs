//! An attention request's state (`attentionRequests.ts`; docs/architecture/05, "Attention request lifecycle").

use althar_domain::{ATTENTION_REQUEST_LIFECYCLE, AttentionState};

use super::Move;
use crate::ledger::{Set, WriteError, Writing};

/// A call, open, as every call starts, with what else `columns` holds. `by` names it for the log.
pub fn open_attention(writing: &Writing<'_>, columns: Set, by: &str) -> Result<(), WriteError> {
    writing.make(
        &ATTENTION_REQUEST_LIFECYCLE,
        "attention_requests",
        AttentionState::Open,
        columns,
        by,
    )
}

/// Moves a call from wherever it stands: its new revision.
pub fn move_attention(
    writing: &Writing<'_>,
    attention_id: &str,
    call: Move<AttentionState>,
) -> Result<i64, WriteError> {
    writing.move_there(
        &ATTENTION_REQUEST_LIFECYCLE,
        "attention_requests",
        attention_id,
        call,
    )
}
