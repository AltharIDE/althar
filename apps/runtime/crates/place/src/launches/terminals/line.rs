//! The order in which what is asked of a terminal is done: as it was asked. Each asking is answered in a task of its own, so
//! two keys pressed one after the other could change places on the way; so each takes its place as it comes, before it is
//! known whether it may be done at all, and one that may not leaves its place to the next.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use tokio::sync::Notify;

use super::super::launch::locked;

#[derive(Default)]
struct Waiting {
    came: u64,
    places: BTreeSet<u64>,
}

/// Those waiting their turn.
#[derive(Default)]
pub struct Line {
    waiting: Mutex<Waiting>,
    moved: Notify,
}

/// A place in a line, left as it is dropped.
pub struct Place {
    line: Arc<Line>,
    at: u64,
}

impl Line {
    /// The next place in it.
    pub fn join(self: &Arc<Self>) -> Place {
        let mut waiting = locked(&self.waiting);
        waiting.came += 1;
        let at = waiting.came;
        waiting.places.insert(at);
        Place {
            line: self.clone(),
            at,
        }
    }
}

impl Place {
    /// Over once everyone before has left.
    pub async fn turn(&self) {
        loop {
            let moved = self.line.moved.notified();
            tokio::pin!(moved);
            // Listening before looking: one that leaves between the two still wakes it.
            moved.as_mut().enable();
            if locked(&self.line.waiting).places.first() == Some(&self.at) {
                return;
            }
            moved.await;
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        locked(&self.line.waiting).places.remove(&self.at);
        self.line.moved.notify_waiters();
    }
}
