//! Whether the computer is online (ADR-060; packages/runtime/src/connections/connectivity.ts). The desktop app says so, from its
//! own reading of the network, whenever it changes; without an app to say it, as for the command-line client, it is online.

use std::sync::{Arc, Mutex, PoisonError};

use althar_kit::background::Queue;

#[derive(Debug)]
struct Said {
    online: bool,
    /// Woken by each change, in the same step it is said in.
    wakes: Vec<Queue<()>>,
}

/// Whether the computer is online, as the app last said. Cloning it shares it.
#[derive(Clone, Debug)]
pub struct Connectivity(Arc<Mutex<Said>>);

impl Default for Connectivity {
    fn default() -> Self {
        let online = Said {
            online: true,
            wakes: Vec::new(),
        };
        Self(Arc::new(Mutex::new(online)))
    }
}

impl Connectivity {
    fn said(&self) -> std::sync::MutexGuard<'_, Said> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Online until the app says otherwise.
    pub fn is_online(&self) -> bool {
        self.said().online
    }

    /// The app says whether the computer is online: who listens hears a change.
    pub fn set(&self, online: bool) {
        let mut said = self.said();
        if said.online != online {
            said.online = online;
            for queue in &said.wakes {
                queue.offer(());
            }
        }
    }

    /// Has each change from here on wake what takes from `queue`.
    pub fn wakes(&self, queue: Queue<()>) {
        self.said().wakes.push(queue);
    }
}
