//! A card of issue changes' state (packages/runtime/src/workflow/tasks/issueChanges.ts; docs/architecture/06, "Changing
//! issues"). What makes a move records its fact with it, in one transaction with its card.

use althar_domain::{ISSUE_CHANGE_LIFECYCLE, IssueChangeState};

use super::MoveFrom;
use crate::ledger::{WriteError, Writing};

/// Moves a card's changes only from where they may stand: their new revision, or none where they stand elsewhere or aren't
/// there.
pub fn move_issue_changes_from(
    writing: &Writing<'_>,
    changes_id: &str,
    MoveFrom { from, edge }: MoveFrom<'_, IssueChangeState>,
) -> Result<Option<i64>, WriteError> {
    writing.move_row(
        &ISSUE_CHANGE_LIFECYCLE,
        "issue_changes",
        changes_id,
        Some(from),
        edge,
    )
}
