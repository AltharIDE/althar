//! A saved workspace as it is dialed (Electron's `main/workspaces/process.ts`, its `dialed` and `relayedDials`): through
//! Althar's relay too, by the relay names kept with it, only while the person's Althar account is on. Off, it's reached
//! at its own address alone, as before the relay; its names stay kept, for when it is on again.
//!
//! Electron ran each connection in a utility process of its own; here a connection is made in the app's own process,
//! over the contract's transports, so what `process.ts` did besides (forking, its messages, killing a helper that
//! ignored a close) has nothing to port.

use std::cell::RefCell;
use std::collections::BTreeSet;

use super::model::{Reach, RemoteWorkspace};

/// A workspace as it's dialed: with its relay names only where `relayed`.
pub fn dialed(workspace: &RemoteWorkspace, relayed: bool) -> RemoteWorkspace {
    let mut dialed = workspace.clone();
    if !relayed && let Reach::Https { https } = &mut dialed.reach {
        https.relays = None;
    }
    dialed
}

/// The workspaces last dialed through Althar's relay too, by their saved id: those to dial again at their own address
/// alone as the account goes off, so neither a connection under way nor one made through the relay goes on reaching it.
#[derive(Default)]
pub struct RelayedDials(RefCell<BTreeSet<String>>);

impl RelayedDials {
    /// A workspace dialed as given: through the relay too where it went with relay names.
    pub fn dialed(&self, id: &str, workspace: &RemoteWorkspace) {
        let relayed = workspace
            .https()
            .and_then(|https| https.relays.as_ref())
            .is_some_and(|relays| !relays.is_empty());
        if relayed {
            self.0.borrow_mut().insert(id.to_owned());
        } else {
            self.0.borrow_mut().remove(id);
        }
    }

    /// Every workspace dialed through the relay too, each once: they're dialed again.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.borrow_mut())
            .into_iter()
            .collect()
    }
}
