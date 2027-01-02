//! What stopped a step, given to the words that say it.

use althar_contract::StuckStep;
use althar_words::args::{Stuck, StuckLimit};

/// A stuck step as its sentences read it.
pub fn stuck_words(stuck: &StuckStep) -> Stuck<'_> {
    Stuck {
        why: stuck.why.as_str(),
        detail: stuck.detail.as_deref(),
        service: stuck.service.as_deref(),
        round: stuck.round.into(),
        open: stuck.open.into(),
        limit: stuck.limit.as_ref().map(|limit| StuckLimit {
            left: limit.left.map(Into::into),
        }),
        queued: stuck.queued,
        into: stuck.into.as_deref(),
    }
}
