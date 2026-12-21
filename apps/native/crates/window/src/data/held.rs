//! What a screen holds of its workspace's store while it shows (the renderer's `useHeld`, `data/synced.ts`): each
//! collection it shows is held, so the store reads what it lacks and follows it; what it shows no more is let go, and
//! all of it as the screen goes. What the store kept of each shows at once, never empty before it is read.

use std::rc::Rc;

use althar_client::Workspace;
use althar_store::wire::CollectionKey;

/// The collections a screen holds while it shows.
pub struct Holds {
    workspace: Rc<Workspace>,
    held: Vec<CollectionKey>,
}

impl Holds {
    pub fn new(workspace: Rc<Workspace>) -> Holds {
        Holds {
            workspace,
            held: Vec::new(),
        }
    }

    /// Holds these and no others: what the store kept of each shows now, and what it lacks is read.
    pub fn set(&mut self, wanted: Vec<CollectionKey>) {
        if wanted == self.held {
            return;
        }
        let synced = self.workspace.synced();
        let spawn = &self.workspace.runtime().spawn;
        for key in &wanted {
            if !self.held.contains(key) {
                spawn.spawn(synced.hold(key.clone()));
            }
        }
        for key in &self.held {
            if !wanted.contains(key) {
                synced.release(key);
            }
        }
        self.held = wanted;
    }

    pub fn held(&self) -> &[CollectionKey] {
        &self.held
    }
}

impl Drop for Holds {
    fn drop(&mut self) {
        let synced = self.workspace.synced();
        for key in &self.held {
            synced.release(key);
        }
    }
}
