//! Who is told that something of a project's changed, its runs or its terminals: which projects changed since each last
//! asked. What is told is then read as it is, whole, so one who asks slowly is told of each project once, and nothing waits
//! for them meanwhile.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::watch;

use super::launch::locked;

/// The changes there were.
#[derive(Default)]
pub(super) struct Told {
    /// How many.
    changes: watch::Sender<u64>,
    /// By project, its last, by its number among them all.
    changed: Mutex<HashMap<String, u64>>,
}

/// The projects that change, for one who watches.
pub(super) struct Since {
    told: Arc<Told>,
    changes: watch::Receiver<u64>,
    seen: u64,
}

impl Told {
    /// Says that a project's changed.
    pub fn tell(&self, project_id: &str) {
        self.changes.send_modify(|changes| {
            *changes += 1;
            locked(&self.changed).insert(project_id.to_owned(), *changes);
        });
    }

    /// What changes from now on.
    pub fn watch(self: &Arc<Self>) -> Since {
        let changes = self.changes.subscribe();
        let seen = *changes.borrow();
        Since {
            told: self.clone(),
            changes,
            seen,
        }
    }
}

impl Since {
    /// The projects that changed since it was last asked, what changed longest ago first, once there are any.
    pub async fn next(&mut self) -> Vec<String> {
        let seen = self.seen;
        // It never ends, as whoever tells is held here too.
        if let Ok(now) = self.changes.wait_for(|now| *now > seen).await {
            self.seen = *now;
        }
        let mut projects: Vec<(u64, String)> = {
            let changed = locked(&self.told.changed);
            let since = changed.iter().filter(|(_, at)| **at > seen);
            since.map(|(id, at)| (*at, id.clone())).collect()
        };
        projects.sort();
        projects.into_iter().map(|(_, project)| project).collect()
    }
}
