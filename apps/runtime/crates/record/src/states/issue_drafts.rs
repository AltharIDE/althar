//! An issue draft's state (`issueDraftStates.ts`; docs/architecture/06, "Drafting issues"). What makes a move records its fact with
//! it, in one transaction with its card.

use althar_domain::{ISSUE_DRAFT_LIFECYCLE, IssueDraftState};

use super::MoveFrom;
use crate::ledger::{Set, WriteError, Writing};

/// An issue draft, pending, as every draft starts, with what else `columns` holds. `by` names it for the log.
pub fn new_issue_draft(writing: &Writing<'_>, columns: Set, by: &str) -> Result<(), WriteError> {
    writing.make(
        &ISSUE_DRAFT_LIFECYCLE,
        "issue_drafts",
        IssueDraftState::Pending,
        columns,
        by,
    )
}

/// Moves a draft only from where its caller read it stands: its new revision, or none where it stands elsewhere or isn't
/// there.
pub fn move_issue_draft_from(
    writing: &Writing<'_>,
    draft_id: &str,
    MoveFrom { from, edge }: MoveFrom<'_, IssueDraftState>,
) -> Result<Option<i64>, WriteError> {
    writing.move_row(
        &ISSUE_DRAFT_LIFECYCLE,
        "issue_drafts",
        draft_id,
        Some(from),
        edge,
    )
}
