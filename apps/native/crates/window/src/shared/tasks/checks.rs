//! A check as the kit lists it (`shared/tasks/checks.ts`): one that said nothing counts as passed, with what it said.

use althar_contract::{ChecksSummaryListItem, ChecksSummaryListItemState};

/// A check's state, as the kit says it.
// kit: foundations/CheckState once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Queued,
    Running,
    Passed,
    Failed,
    Skipped,
}

/// A check as the kit lists it (`ChangeCheck`).
// kit: primitives/ChangeCheck once ported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeCheck {
    pub id: String,
    pub name: String,
    pub state: CheckState,
    pub detail: Option<String>,
}

pub fn check_of(check: &ChecksSummaryListItem, index: usize) -> ChangeCheck {
    let state = match check.state {
        ChecksSummaryListItemState::Queued => CheckState::Queued,
        ChecksSummaryListItemState::Running => CheckState::Running,
        ChecksSummaryListItemState::Failed => CheckState::Failed,
        ChecksSummaryListItemState::Skipped => CheckState::Skipped,
        _ => CheckState::Passed,
    };
    let said = match check.state {
        ChecksSummaryListItemState::Neutral => Some("neutral".to_string()),
        ChecksSummaryListItemState::Cancelled => Some("cancelled".to_string()),
        _ => check.summary.clone(),
    };
    ChangeCheck {
        id: format!("{index}-{}", check.name),
        name: check.name.clone(),
        state,
        detail: said,
    }
}
