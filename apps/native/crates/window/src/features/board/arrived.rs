//! Which tasks have moved into Settled, kept by this window across launches: a card moves there once, when it settles,
//! and never again. Drawn in Settled later (after a lane change it made back to work, a refresh, a new snapshot, a
//! reload, a restart, another tab of the shelf) it is just there. By task, not by when it settled: a task its lead
//! works on again and that settles again has already arrived.
//!
//! It moves in only where this window watched it settle: it was drawn outside Settled (`watch`) and has now come in. A
//! task that first shows up settled, in a snapshot that comes later, an older page, or from before this was kept,
//! settled before this window looked, so it is drawn there as it is. Every task drawn in Settled is kept, none
//! forgotten: an id is a few bytes, and one forgotten would move in again.

use std::cell::RefCell;
use std::collections::HashSet;

use indexmap::IndexSet;

use crate::state::Saved;

const STORED: &str = "althar.arrived";

/// What this window knows of the tasks that moved into Settled: what it kept, and what it drew outside Settled so far.
pub struct Arrived {
    saved: Saved,
    arrived: RefCell<Option<IndexSet<String>>>,
    /// Tasks drawn outside Settled in this window, so far.
    watched: RefCell<HashSet<String>>,
}

impl Arrived {
    pub fn new(saved: Saved) -> Arrived {
        Arrived {
            saved,
            arrived: RefCell::new(None),
            watched: RefCell::new(HashSet::new()),
        }
    }

    fn load<R>(&self, read: impl FnOnce(&mut IndexSet<String>) -> R) -> R {
        let mut arrived = self.arrived.borrow_mut();
        // What can't be read remembers nothing across launches; this window still does.
        let known = arrived.get_or_insert_with(|| {
            self.saved
                .get_json::<Vec<serde_json::Value>>(STORED)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect()
        });
        read(known)
    }

    /// Whether the task has moved into Settled before.
    pub fn has_arrived(&self, task_id: &str) -> bool {
        self.load(|known| known.contains(task_id))
    }

    /// Records tasks drawn in Settled: they have arrived.
    pub fn mark_arrived(&self, task_ids: &[String]) {
        let all = self.load(|known| {
            let before = known.len();
            known.extend(task_ids.iter().cloned());
            (known.len() != before).then(|| known.iter().cloned().collect::<Vec<_>>())
        });
        if let Some(all) = all {
            self.saved.set_json(STORED, &all);
        }
    }

    /// Records tasks drawn outside Settled: if one settles now, this window watched it do so.
    pub fn watch(&self, task_ids: &[String]) {
        self.watched.borrow_mut().extend(task_ids.iter().cloned());
    }

    /// Whether a task drawn in Settled is just there: it arrived before, or this window never saw it outside Settled.
    pub fn arrives_quietly(&self, task_id: &str) -> bool {
        self.has_arrived(task_id) || !self.watched.borrow().contains(task_id)
    }

    /// Forgets what this window held in memory, as a window reloaded does: what it kept is read again.
    pub fn forget(&self) {
        *self.arrived.borrow_mut() = None;
        self.watched.borrow_mut().clear();
    }
}
