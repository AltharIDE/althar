//! Whether the computer is online (ADR-060; packages/runtime/src/connections/connectivity.ts). The desktop app says so, from its
//! own reading of the network, whenever it changes; without an app to say it, as for the command-line client, it is online.

use std::sync::Arc;

use tokio::sync::watch;

/// Whether the computer is online, as the app last said. Cloning it shares it.
#[derive(Clone, Debug)]
pub struct Connectivity(Arc<watch::Sender<bool>>);

impl Default for Connectivity {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(true)))
    }
}

impl Connectivity {
    /// Online until the app says otherwise.
    pub fn is_online(&self) -> bool {
        *self.0.borrow()
    }

    /// The app says whether the computer is online: who listens hears a change.
    pub fn set(&self, online: bool) {
        self.0.send_if_modified(|was| {
            let changed = *was != online;
            *was = online;
            changed
        });
    }

    /// Hears each change from here on.
    pub fn changes(&self) -> watch::Receiver<bool> {
        self.0.subscribe()
    }
}
