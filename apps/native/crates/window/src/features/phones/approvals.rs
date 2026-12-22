//! Whether each paired phone approves (`useApprovals.ts`, ADR-119), where the window lets phones approve. Let it approve
//! makes an enrollment for the phone, which the phone finds itself in Althar and finishes within five minutes; its key then
//! shows here by the print the phone shows too, where it is kept and what unlocks it, to confirm or remove; once
//! confirmed, Stop approvals takes it off. Every press shows at once, held over the reads until one says the same, and a
//! refusal comes back with its line. Read again on every change the workspace says of its devices.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use althar_client::reads::{Heard, Place, touches};
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    Approver, ConfirmApproverPayload, CreateApproverEnrollmentPayload, RevokeApproverPayload, calls,
};
use althar_words::words;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::model::paired_words;
use crate::model::{Scope, State};
use crate::shared::ticks::{Pace, Ticks};

/// How long an enrollment may be finished in, in milliseconds (the contract's `APPROVER_ENROLLMENT_LIFETIME`).
const LIFETIME: u64 = 5 * 60_000;

/// Whether a phone approves, as its row shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Approval {
    Off,
    /// Asked: what is left of its enrollment, in milliseconds.
    Waiting(u64),
    /// Its key enrolled, to confirm.
    Confirm {
        print: String,
        place: &'static str,
        unlock: &'static str,
    },
    On {
        since: String,
        place: &'static str,
    },
}

#[derive(Default)]
struct Held {
    /// None before they are read, or where they can't be: then the window says nothing of approvals.
    approvers: Option<Vec<Approver>>,
    /// Phones asked to approve: when, by this window's clock, the enrollment of each runs out.
    waiting: BTreeMap<String, u64>,
    /// Confirmed or taken off here: neither goes back, and an approver's id is never used again.
    confirmed: BTreeSet<String>,
    stopped: BTreeSet<String>,
    problem: Option<String>,
}

impl Held {
    /// A device's approver, where it has one not taken off.
    fn of(&self, device_id: &str) -> Option<&Approver> {
        self.approvers.as_ref()?.iter().find(|one| {
            one.device_id == device_id
                && one.revoked_at.is_none()
                && !self.stopped.contains(&one.approver_id)
        })
    }
}

/// The print of a key, as the phone shows it too: its fingerprint's first sixteen figures, in fours.
pub fn print_of(fingerprint: &str) -> String {
    let figures: Vec<char> = fingerprint.chars().take(16).collect();
    figures
        .chunks(4)
        .map(|four| four.iter().collect::<String>().to_uppercase())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Where an approver's key is kept, in a sentence.
fn place_of(approver: &Approver) -> &'static str {
    let t = &words().app.connections.approvals.kept;
    match approver.protection.as_str() {
        "secure_enclave" => t.secure_enclave,
        "strongbox" => t.strongbox,
        "tee" => t.tee,
        "software" => t.software,
        _ => t.unknown,
    }
}

/// What each approval asks for on its phone: Face ID on an iPhone, a fingerprint on Android.
fn unlock_of(approver: &Approver) -> &'static str {
    let t = &words().app.connections.approvals.unlock;
    match (approver.unlock.as_str(), approver.platform.as_str()) {
        ("biometric", "ios") => t.biometric_ios,
        ("biometric", "android") => t.biometric_android,
        ("biometric", _) => t.biometric,
        ("passcode", _) => t.passcode,
        _ => t.unknown,
    }
}

pub struct ApprovalsModel {
    workspace: Rc<Workspace>,
    held: State<Held>,
    begun: Rc<Cell<u64>>,
    listener: Cell<Option<u64>>,
    ticks: Ticks,
    scope: Scope,
}

impl ApprovalsModel {
    /// None where the window can't let a phone approve.
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> Option<Rc<ApprovalsModel>> {
        let calls = workspace.calls();
        if !calls.can_call("ListApprovers") || !calls.can_call("CreateApproverEnrollment") {
            return None;
        }
        let model = Rc::new(ApprovalsModel {
            workspace,
            held: State::new(Held::default(), scope),
            begun: Rc::default(),
            listener: Cell::new(None),
            ticks: Ticks::new(scope),
            scope: scope.clone(),
        });
        let weak = Rc::downgrade(&model);
        model
            .listener
            .set(Some(model.workspace.feed().listen(move |heard| {
                let moves = match heard {
                    Heard::SnapshotRequired { .. } => true,
                    Heard::Changed { touching, .. } => touches(touching).contains(&Place::Devices),
                    _ => false,
                };
                if moves && let Some(model) = weak.upgrade() {
                    model.read();
                }
            })));
        model.read();
        Some(model)
    }

    fn read(self: &Rc<Self>) {
        let at = self.begun.get() + 1;
        self.begun.set(at);
        let model = self.clone();
        self.scope.detach(async move {
            let read = model
                .workspace
                .calls()
                .call::<calls::ListApprovers>(Default::default())
                .await;
            if let Ok(read) = read
                && model.begun.get() == at
            {
                model.held.update(|held| {
                    held.approvers = Some(read.approvers);
                    // A phone asked is waited on until its key is read.
                    let mut waiting = std::mem::take(&mut held.waiting);
                    waiting.retain(|device, _| held.of(device).is_none());
                    held.waiting = waiting;
                });
                model.tick();
            }
        });
    }

    fn tick(&self) {
        let waits = self.held.read(|held| !held.waiting.is_empty());
        self.ticks
            .at(if waits { Pace::Seconds } else { Pace::Never });
    }

    /// Whether a phone approves; none where the window doesn't say.
    pub fn of(&self, device_id: &str, now: Timestamp, zone: &TimeZone) -> Option<Approval> {
        let at = self.scope.now();
        self.held.read(|held| {
            held.approvers.as_ref()?;
            let Some(approver) = held.of(device_id) else {
                let left = held
                    .waiting
                    .get(device_id)
                    .map_or(0, |until| until.saturating_sub(at));
                return Some(if left > 0 {
                    Approval::Waiting(left)
                } else {
                    Approval::Off
                });
            };
            if approver.confirmed_at.is_none() && !held.confirmed.contains(&approver.approver_id) {
                return Some(Approval::Confirm {
                    print: print_of(&approver.fingerprint),
                    place: place_of(approver),
                    unlock: unlock_of(approver),
                });
            }
            Some(Approval::On {
                since: match &approver.confirmed_at {
                    Some(at) => paired_words(at, now, zone),
                    None => words().app.connections.pairing.today.to_owned(),
                },
                place: place_of(approver),
            })
        })
    }

    pub fn problem(&self) -> Option<String> {
        self.held.read(|held| held.problem.clone())
    }

    /// Shows a press at once, sends it, and takes it back, saying why, where the workspace refuses.
    fn press<R: 'static>(
        self: &Rc<Self>,
        show: impl FnOnce(&mut Held),
        sent: impl Future<Output = Result<R, Failed>> + 'static,
        kept: impl FnOnce(&mut Held) + 'static,
        back: impl FnOnce(&mut Held) + 'static,
    ) {
        self.held.update(|held| {
            held.problem = None;
            show(held);
        });
        self.tick();
        let model = self.clone();
        self.scope.detach(async move {
            let done = sent.await;
            model.held.update(|held| match &done {
                Ok(_) => kept(held),
                Err(failed) => {
                    back(held);
                    held.problem = Some(failed.words());
                }
            });
            model.tick();
        });
    }

    pub fn let_approve(self: &Rc<Self>, device_id: &str) {
        let sent = self
            .workspace
            .calls()
            .call::<calls::CreateApproverEnrollment>(CreateApproverEnrollmentPayload {
                device_id: device_id.to_owned(),
                extra: Default::default(),
            });
        let (id, again, gone) = (
            device_id.to_owned(),
            device_id.to_owned(),
            device_id.to_owned(),
        );
        let (until, scope) = (self.scope.now() + LIFETIME, self.scope.clone());
        self.press(
            |held| {
                held.waiting.insert(id, until);
            },
            sent,
            // Counted from when the workspace made it, as it answered: by this window's clock, never the workspace's.
            move |held| {
                if held.of(&again).is_none() {
                    held.waiting.insert(again, scope.now() + LIFETIME);
                }
            },
            move |held| {
                held.waiting.remove(&gone);
            },
        );
    }

    fn approver_id(&self, device_id: &str) -> Option<String> {
        self.held
            .read(|held| held.of(device_id).map(|one| one.approver_id.clone()))
    }

    pub fn confirm(self: &Rc<Self>, device_id: &str) {
        let Some(id) = self.approver_id(device_id) else {
            return;
        };
        let sent = self
            .workspace
            .calls()
            .call::<calls::ConfirmApprover>(ConfirmApproverPayload {
                approver_id: id.clone(),
                command_id: command_id(),
                extra: Default::default(),
            });
        let gone = id.clone();
        self.press(
            |held| {
                held.confirmed.insert(id);
            },
            sent,
            |_| {},
            move |held| {
                held.confirmed.remove(&gone);
            },
        );
    }

    pub fn stop(self: &Rc<Self>, device_id: &str) {
        let Some(id) = self.approver_id(device_id) else {
            return;
        };
        let sent = self
            .workspace
            .calls()
            .call::<calls::RevokeApprover>(RevokeApproverPayload {
                approver_id: id.clone(),
                command_id: command_id(),
                extra: Default::default(),
            });
        let (gone, device) = (id.clone(), device_id.to_owned());
        self.press(
            |held| {
                held.stopped.insert(id);
                held.waiting.remove(&device);
            },
            sent,
            |_| {},
            move |held| {
                held.stopped.remove(&gone);
            },
        );
    }
}

impl Drop for ApprovalsModel {
    fn drop(&mut self) {
        if let Some(listener) = self.listener.take() {
            self.workspace.feed().unlisten(listener);
        }
    }
}
