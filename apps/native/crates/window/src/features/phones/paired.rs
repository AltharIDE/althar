//! What the window's workspace has paired with a code (`usePairedPhones`, `features/phones/usePairing.ts`): phones, and
//! computers that connected the same way, which it doesn't tell apart. Read again as its devices change, with Remove at
//! once. Each removal is held by its device until a fresh read from the workspace no longer has it, so a read begun
//! before the press can't bring it back, and a refusal puts back only the device it was for.

use std::collections::BTreeSet;
use std::rc::Rc;

use althar_client::reads::cache::{Again, Watch};
use althar_client::reads::feed::Heard;
use althar_client::reads::keys;
use althar_client::reads::touches::{PlaceKind, touches_any};
use althar_client::{Workspace, command_id};
use althar_contract::{Lane, RegisteredClient, RevokeConnectionDevicePayload, calls};

use super::pairing::problem_of;
use crate::model::{Scope, State};

#[derive(Default)]
struct Held {
    /// Paired while this is open.
    fresh: BTreeSet<String>,
    removing: BTreeSet<String>,
    problem: Option<String>,
}

pub struct PairedPhones {
    workspace: Rc<Workspace>,
    scope: Scope,
    devices: Watch<Vec<RegisteredClient>>,
    held: State<Held>,
    listening: u64,
}

/// A device as it is listed: paired while this is open, or before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phone {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub fresh: bool,
}

impl PairedPhones {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> PairedPhones {
        let told = scope.clone();
        let devices = workspace
            .reads()
            .watch(&keys::phone_devices(), true, move || told.changed());
        // A device paired or taken off from elsewhere, as from the phone itself: a change of the workspace's devices.
        let reads = workspace.reads().clone();
        let listening = workspace.feed().listen(move |heard| {
            if matches!(heard, Heard::Changed { touching, .. } if touches_any(touching, PlaceKind::Devices)) {
                reads.invalidate(&keys::phone_devices().key, Again::Shown, Lane::Immediate);
            }
        });
        PairedPhones {
            devices,
            held: State::new(Held::default(), scope),
            listening,
            scope: scope.clone(),
            workspace,
        }
    }

    /// What is paired and not taken off here; none until read.
    pub fn list(&self) -> Option<Vec<Phone>> {
        let devices = self.devices.data()?;
        let held = self.held.get();
        Some(
            devices
                .iter()
                .filter(|device| !held.removing.contains(&device.device_id))
                .map(|device| Phone {
                    id: device.device_id.clone(),
                    name: device.name.clone(),
                    created_at: device.created_at.clone(),
                    fresh: held.fresh.contains(&device.device_id),
                })
                .collect(),
        )
    }

    /// What a removal came to, or that the list couldn't be read: rather than looking like a workspace with no phones.
    pub fn problem(&self) -> Option<String> {
        let said = self.held.read(|held| held.problem.clone());
        said.or_else(|| {
            let failed = self.devices.failed()?;
            self.devices.data().is_none().then(|| problem_of(&failed))
        })
    }

    /// A phone paired, just now.
    pub fn paired(&self, device_id: &str) {
        self.held
            .update(|held| held.fresh.insert(device_id.to_owned()));
        self.workspace
            .reads()
            .refetch(&keys::phone_devices().key, Lane::Immediate);
    }

    /// Takes a device off: gone at once, back with why where the workspace refuses.
    pub fn remove(&self, device_id: &str) {
        let id = device_id.to_owned();
        self.held.update(|held| {
            held.problem = None;
            held.removing.insert(id.clone());
        });
        let sending = self
            .workspace
            .calls()
            .call::<calls::RevokeConnectionDevice>(RevokeConnectionDevicePayload {
                command_id: command_id(),
                device_id: id.clone(),
                extra: Default::default(),
            });
        let (reads, held) = (self.workspace.reads().clone(), self.held.clone());
        self.scope.detach(async move {
            if let Err(failed) = sending.await {
                held.update(|held| {
                    held.removing.remove(&id);
                    held.problem = Some(problem_of(&failed));
                });
                return;
            }
            // It shows again only once a fresh list has landed; where that read fails, the list in hand still has it, so it
            // stays hidden: the workspace took it off.
            if reads
                .fetch(&keys::phone_devices(), Lane::Immediate)
                .await
                .is_ok()
            {
                held.update(|held| held.removing.remove(&id));
            }
        });
    }
}

impl Drop for PairedPhones {
    fn drop(&mut self) {
        self.workspace.feed().unlisten(self.listening);
    }
}
