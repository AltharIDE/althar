//! Whether each paired phone approves (ADR-119, `useApprovals.ts`), where the window lets phones approve: the
//! workspace's owner, as this computer's own window is. Let it approve makes an enrollment for the phone, which the
//! phone finds itself in Althar and finishes within five minutes; its key then shows here by the print the phone shows
//! too, where it is kept and what unlocks it, to confirm or remove; once confirmed, Stop approvals takes it off. Every
//! press shows at once, held over the reads until one says the same, and a refusal comes back with its line. The
//! approvers are read again on every change the workspace says of its devices, as an approver's is.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use althar_client::reads::{Heard, Place, touches};
use althar_client::{Failed, Pressed, Presses, Workspace, command_id};
use althar_contract::{
    Approver, ApproverPlatform2, ApproverProtection, ApproverUnlock, ConfirmApproverPayload,
    CreateApproverEnrollmentPayload, NoPayload, RevokeApproverPayload, calls,
};
use althar_words::words;
use futures_lite::future::FutureExt;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::model::paired_words;
use crate::model::{Scope, State};
use crate::shared::ticks::{Pace, Ticks};

/// How long a phone asked to approve has to finish, in milliseconds (the contract's `APPROVER_ENROLLMENT_LIFETIME`).
pub const ENROLLMENT_LIFETIME: u64 = 5 * 60_000;

/// What the window holds of its own presses until a read says the same.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// Phones asked to approve, by device: when, by this window's clock, the enrollment made for each runs out.
    pub waiting: BTreeMap<String, u64>,
    /// Approvers confirmed here: none goes back to unconfirmed, so each is held for good.
    pub confirmed: BTreeSet<String>,
    /// Approvers taken off here: an approver's id is never used again, so each is held for good.
    pub stopped: BTreeSet<String>,
}

/// Whether a phone approves, as its row shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Approval {
    /// It doesn't: Let it approve.
    Off,
    /// Asked: the phone finishes in Althar within what is left, in milliseconds.
    Waiting { left: u64 },
    /// Its key enrolled, to confirm: the print the phone shows too, where it is kept, and what each approval asks for.
    Confirm {
        print: String,
        place: String,
        unlock: String,
    },
    /// It approves: since when, and where its key is kept.
    On { since: String, place: String },
}

/// An approver's fingerprint as a person compares it, the window's against the phone's (the contract's
/// `approverPrint`): its first sixteen hex digits, in capitals, in fours.
pub fn approver_print(fingerprint: &str) -> String {
    let digits: Vec<char> = fingerprint.to_uppercase().chars().take(16).collect();
    digits
        .chunks(4)
        .map(|four| four.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Where an approver's key is kept, in a sentence.
fn place_of(approver: &Approver) -> &'static str {
    let kept = words().app.connections.approvals.kept;
    match approver.protection {
        ApproverProtection::SecureEnclave => kept.secure_enclave,
        ApproverProtection::Strongbox => kept.strongbox,
        ApproverProtection::Tee => kept.tee,
        ApproverProtection::Software => kept.software,
        _ => kept.unknown,
    }
}

/// What each approval asks for on its phone, in a sentence: Face ID on an iPhone, a fingerprint on Android.
fn unlock_of(approver: &Approver) -> &'static str {
    let unlock = words().app.connections.approvals.unlock;
    match (&approver.unlock, &approver.platform) {
        (ApproverUnlock::Biometric, ApproverPlatform2::Ios) => unlock.biometric_ios,
        (ApproverUnlock::Biometric, ApproverPlatform2::Android) => unlock.biometric_android,
        (ApproverUnlock::Biometric, _) => unlock.biometric,
        (ApproverUnlock::Passcode, _) => unlock.passcode,
        _ => unlock.unknown,
    }
}

/// A device's approver, where it has one not taken off.
fn approver_of<'a>(
    approvers: &'a [Approver],
    held: &Held,
    device_id: &str,
) -> Option<&'a Approver> {
    approvers.iter().find(|one| {
        one.device_id == device_id
            && one.revoked_at.is_none()
            && !held.stopped.contains(&one.approver_id)
    })
}

/// Whether a phone approves, as its row shows it, from the approvers read and what the window holds: at `now` by the
/// window's clock, in milliseconds, and `today`, which says the day it approves since.
pub fn approval_of(
    device_id: &str,
    approvers: &[Approver],
    held: &Held,
    now: u64,
    today: Timestamp,
    zone: &TimeZone,
) -> Approval {
    let Some(approver) = approver_of(approvers, held, device_id) else {
        let left = held
            .waiting
            .get(device_id)
            .map_or(0, |until| until.saturating_sub(now));
        return if left > 0 {
            Approval::Waiting { left }
        } else {
            Approval::Off
        };
    };
    let place = place_of(approver).to_owned();
    if approver.confirmed_at.is_none() && !held.confirmed.contains(&approver.approver_id) {
        return Approval::Confirm {
            print: approver_print(&approver.fingerprint),
            place,
            unlock: unlock_of(approver).to_owned(),
        };
    }
    // Confirmed here, and not yet read so: today.
    let confirmed = approver
        .confirmed_at
        .clone()
        .unwrap_or_else(|| today.to_string());
    Approval::On {
        since: paired_words(&confirmed, today, zone),
        place,
    }
}

#[derive(Default)]
struct Inner {
    /// None until they are read, and where they can't be.
    approvers: Option<Vec<Approver>>,
    held: Held,
    problem: Option<String>,
}

/// The approvals of the phones a window lists, and what their presses do.
pub struct Approvals {
    workspace: Rc<Workspace>,
    /// Whether the window may let a phone approve at all.
    asks: bool,
    state: State<Inner>,
    /// Reads begun, in order: only the latest one's answer shows.
    begun: Rc<Cell<u64>>,
    listener: Cell<Option<u64>>,
    presses: Presses,
    ticks: Ticks,
    scope: Scope,
}

impl Approvals {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> Rc<Approvals> {
        let calls = workspace.calls();
        let asks = calls.can_call("ListApprovers") && calls.can_call("CreateApproverEnrollment");
        let approvals = Rc::new(Approvals {
            workspace,
            asks,
            state: State::new(Inner::default(), scope),
            begun: Rc::default(),
            listener: Cell::new(None),
            presses: Presses::new(),
            ticks: Ticks::new(scope),
            scope: scope.clone(),
        });
        if !asks {
            return approvals;
        }
        // An approver enrolled, confirmed or taken off, or an enrollment made, is a change of its device's.
        let weak = Rc::downgrade(&approvals);
        let listener = approvals.workspace.feed().listen(move |heard| {
            let moved = match heard {
                Heard::Changed { touching, .. } => touches(touching).contains(&Place::Devices),
                // Read afresh, the workspace may say anything of them.
                Heard::SnapshotRequired { .. } => true,
                _ => false,
            };
            if moved && let Some(approvals) = weak.upgrade() {
                approvals.read();
            }
        });
        approvals.listener.set(Some(listener));
        approvals.read();
        approvals
    }

    fn read(self: &Rc<Self>) {
        let at = self.begun.get() + 1;
        self.begun.set(at);
        let approvals = self.clone();
        self.scope.detach(async move {
            let read = approvals
                .workspace
                .calls()
                .call::<calls::ListApprovers>(NoPayload)
                .await;
            if approvals.begun.get() != at {
                return;
            }
            // Where they can't be read, what was read stays: the phones' own list says where the workspace is silent.
            if let Ok(read) = read {
                approvals
                    .state
                    .update(|state| state.approvers = Some(read.approvers));
                approvals.settle();
            }
        });
    }

    /// Lets go of each phone waited on whose key is read or whose enrollment ran out, and ticks while any is left.
    fn settle(&self) {
        let now = self.scope.now();
        self.state.update_if(|state| {
            let Inner {
                approvers, held, ..
            } = state;
            let before = held.waiting.len();
            let read = held.clone();
            held.waiting.retain(|device, until| {
                *until > now
                    && (approvers.as_deref())
                        .is_none_or(|approvers| approver_of(approvers, &read, device).is_none())
            });
            before != held.waiting.len()
        });
        let waiting = self.state.read(|state| !state.held.waiting.is_empty());
        self.ticks
            .at(if waiting { Pace::Seconds } else { Pace::Never });
    }

    /// Whether the window offers approvals: it may, and the approvers were read.
    pub fn shows(&self) -> bool {
        self.asks && self.state.read(|state| state.approvers.is_some())
    }

    /// Whether a phone approves; none where the window doesn't say.
    pub fn of(&self, device_id: &str) -> Option<Approval> {
        if !self.asks {
            return None;
        }
        let now = self.scope.now();
        self.state.read(|state| {
            let approvers = state.approvers.as_deref()?;
            Some(approval_of(
                device_id,
                approvers,
                &state.held,
                now,
                althar_words::clock::now(),
                &TimeZone::system(),
            ))
        })
    }

    pub fn problem(&self) -> Option<String> {
        self.state.read(|state| state.problem.clone())
    }

    fn press<A: 'static>(&self, pressed: Pressed<A>) {
        self.presses
            .press(self.workspace.runtime().spawn.as_ref(), pressed);
    }

    /// Asks a phone to approve. Counted from when the workspace made its enrollment, which it did as it answered, by
    /// this window's clock and never against the workspace's.
    pub fn let_approve(self: &Rc<Self>, device_id: &str) {
        let device = device_id.to_owned();
        let sent = self
            .workspace
            .calls()
            .call::<calls::CreateApproverEnrollment>(CreateApproverEnrollmentPayload {
                device_id: device.clone(),
                extra: Default::default(),
            });
        let enrolling = {
            let (state, scope, device) = (self.state.clone(), self.scope.clone(), device.clone());
            move || {
                state.update(|state| {
                    let until = scope.now() + ENROLLMENT_LIFETIME;
                    state.held.waiting.insert(device.clone(), until);
                    state.problem = None;
                });
            }
        };
        self.ticks.at(Pace::Seconds);
        // Once it has run out, nothing counts down.
        let (weak, scope) = (Rc::downgrade(self), self.scope.clone());
        self.scope.detach(async move {
            scope.sleep(ENROLLMENT_LIFETIME).await;
            if let Some(approvals) = weak.upgrade() {
                approvals.settle();
            }
        });
        let (kept, state) = (enrolling.clone(), self.state.clone());
        self.press(
            Pressed::new(
                move |_| enrolling(),
                async move { sent.await.map(|_| ()) }.boxed_local(),
                move |failed: Failed, _| {
                    state.update(|state| {
                        state.held.waiting.remove(&device);
                        state.problem = Some(failed.words());
                    });
                },
            )
            .kept(move |(), _| kept()),
        );
    }

    fn approver(&self, device_id: &str) -> Option<String> {
        self.state.read(|state| {
            let approvers = state.approvers.as_deref()?;
            Some(
                approver_of(approvers, &state.held, device_id)?
                    .approver_id
                    .clone(),
            )
        })
    }

    /// Lets the key a phone shows approve.
    pub fn confirm(&self, device_id: &str) {
        let Some(id) = self.approver(device_id) else {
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
        let (shows, keeps, back) = (self.state.clone(), self.state.clone(), self.state.clone());
        let (shown, failed_id) = (id.clone(), id.clone());
        self.press(
            Pressed::new(
                move |_| {
                    shows.update(|state| {
                        state.problem = None;
                        state.held.confirmed.insert(shown);
                    });
                },
                sent,
                move |failed, _| {
                    back.update(|state| {
                        state.held.confirmed.remove(&failed_id);
                        state.problem = Some(failed.words());
                    });
                },
            )
            .kept(move |now: Approver, _| {
                keeps.update(|state| {
                    for one in state.approvers.iter_mut().flatten() {
                        if one.approver_id == id {
                            *one = now.clone();
                        }
                    }
                });
            }),
        );
    }

    /// Takes a phone's key off: one not yet confirmed, or Stop approvals.
    pub fn stop(&self, device_id: &str) {
        let Some(id) = self.approver(device_id) else {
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
        let (shows, keeps, back) = (self.state.clone(), self.state.clone(), self.state.clone());
        let (device, stopped, failed_id) = (device_id.to_owned(), id.clone(), id.clone());
        self.press(
            Pressed::new(
                move |_| {
                    shows.update(|state| {
                        state.problem = None;
                        state.held.stopped.insert(stopped);
                        state.held.waiting.remove(&device);
                    });
                },
                async move { sent.await.map(|_| ()) }.boxed_local(),
                move |failed, _| {
                    back.update(|state| {
                        state.held.stopped.remove(&failed_id);
                        state.problem = Some(failed.words());
                    });
                },
            )
            .kept(move |(), _| {
                keeps.update(|state| {
                    if let Some(approvers) = &mut state.approvers {
                        approvers.retain(|one| one.approver_id != id);
                    }
                });
            }),
        );
    }
}

impl Drop for Approvals {
    fn drop(&mut self) {
        if let Some(listener) = self.listener.take() {
            self.workspace.feed().unlisten(listener);
        }
    }
}
