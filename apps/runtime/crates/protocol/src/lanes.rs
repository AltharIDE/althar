//! The lane a call runs in (`Behind`, `packages/runtime/src/api/api.ts`): a large read the window's feed makes again
//! on almost every change, which its request says nobody waits on (`x-althar-lane: background`), runs behind everything
//! else, a few at a time across every connection, so a press is always answered next. A command, a read a screen waits
//! on and a call whose rules don't put it in that lane never queue there.

use std::sync::Arc;

use althar_wire::rpc::{CallKind, CallRules, Lane};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::rules::{BACKGROUND, Headers, LANE_HEADER};

/// How many reads nobody waits on run at once (`BEHIND_AT_ONCE`).
pub const BEHIND_AT_ONCE: usize = 2;

/// The lane every connection's background reads share. One a launch: each connection is given it.
#[derive(Clone, Debug)]
pub struct Behind(Arc<Semaphore>);

impl Default for Behind {
    fn default() -> Self {
        Behind(Arc::new(Semaphore::new(BEHIND_AT_ONCE)))
    }
}

impl Behind {
    /// Waits for a place in the lane, held until the permit goes.
    pub async fn place(&self) -> OwnedSemaphorePermit {
        // The semaphore is never closed, so it always gives one in the end.
        self.0
            .clone()
            .acquire_owned()
            .await
            .expect("the background lane is never closed")
    }
}

/// Whether a call runs in the background: its request says nobody waits on it, and its rules let it go there. Its reads
/// then go to the store's background reader too, a command's as well; only a call that isn't a command waits its turn
/// in the lane (`queues`).
pub fn in_background(rules: &CallRules, headers: &Headers) -> bool {
    headers.get(LANE_HEADER) == Some(BACKGROUND) && rules.lane == Lane::Background
}

/// Whether a call in the background waits its turn in the lane: one that isn't a command. A command's result is kept
/// for its retry, so it is never held behind reads.
pub fn queues(rules: &CallRules, background: bool) -> bool {
    background && rules.kind != CallKind::Command
}
