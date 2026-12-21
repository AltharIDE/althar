//! The order the person picked for Running, kept by this window across launches, for every project alike: it is their
//! habit, as the lanes they collapse are (`folds`).

use super::lanes::RunningOrder;
use crate::state::Saved;

const STORED: &str = "althar.running";

/// Running's order as the person picked it.
pub fn running_order(saved: &Saved) -> RunningOrder {
    if saved.get(STORED).as_deref() == Some("status") {
        RunningOrder::Status
    } else {
        RunningOrder::Oldest
    }
}

/// Keeps the next one they pick.
pub fn keep_running_order(saved: &Saved, order: RunningOrder) {
    saved.set(
        STORED,
        match order {
            RunningOrder::Status => "status",
            RunningOrder::Oldest => "oldest",
        },
    );
}
