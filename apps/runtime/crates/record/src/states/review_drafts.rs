//! A review draft's state (`reviewDraftStates.ts`; docs/architecture/06, "Reviewing someone else's pull request"). What makes a move records its fact with
//! it, in one transaction with its card.

use althar_domain::{REVIEW_DRAFT_LIFECYCLE, ReviewDraftState};

use super::MoveFrom;
use crate::ledger::{Set, WriteError, Writing};

/// A review draft, pending, as every draft starts, with what else `columns` holds. `by` names it for the log.
pub fn new_review_draft(writing: &Writing<'_>, columns: Set, by: &str) -> Result<(), WriteError> {
    writing.make(
        &REVIEW_DRAFT_LIFECYCLE,
        "review_drafts",
        ReviewDraftState::Pending,
        columns,
        by,
    )
}

/// Moves a draft only from where its caller read it stands: its new revision, or none where it stands elsewhere or isn't
/// there.
pub fn move_review_draft_from(
    writing: &Writing<'_>,
    draft_id: &str,
    MoveFrom { from, edge }: MoveFrom<'_, ReviewDraftState>,
) -> Result<Option<i64>, WriteError> {
    writing.move_row(
        &REVIEW_DRAFT_LIFECYCLE,
        "review_drafts",
        draft_id,
        Some(from),
        edge,
    )
}
