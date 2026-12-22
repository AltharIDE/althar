//! One pairing, from opening to Done (`features/phones/usePairing.ts`): whether phones reach the workspace, letting them
//! in where this window can, and a code asked after until a phone uses it or its five minutes run out. Every press
//! shows its result at once; the workspace catches up behind, and a refusal comes back in the window's words for its
//! code, else in the workspace's.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use althar_client::errors::refusal_of;
use althar_client::reads::cache::Watch;
use althar_client::reads::keys;
use althar_client::{Failed, Pressed, Presses, Workspace, command_id};
use althar_contract::{
    GetPairingStatusPayload, Lane, NoPayload, PairingStatus, PhoneAccess, SetPhoneAccessPayload,
    calls,
};
use althar_words::words;
use url::Url;

use crate::model::{Scope, State};
use crate::shared::ticks::{Pace, Ticks};

/// How often the workspace is asked after the code, in milliseconds.
const STATUS_EVERY: u64 = 1_500;

/// A refusal in the window's words for its code, else the workspace's; one that says nothing, as it not answering.
pub fn problem_of(failed: &Failed) -> String {
    let error = failed.error();
    let coded = error.code.is_some().then(|| failed.words());
    let said = coded.unwrap_or_else(|| error.message.clone());
    if said.trim().is_empty() {
        words().app.connections.pairing.no_answer.to_owned()
    } else {
        said
    }
}

/// Refusals that trying again won't change: this window may not make codes, as its workspace says, or as its own client
/// says before asking.
fn refused(failed: &Failed) -> bool {
    refusal_of(failed.error()).is_some_and(|refusal| {
        ["Forbidden", "WorkspaceKeeps", "WorkspaceLacks"].contains(&refusal.name.as_str())
    })
}

/// What pairing is showing.
// kit: setup/PairPhoneState once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq)]
pub enum Pair {
    Making,
    Closed {
        switchable: bool,
        letting: bool,
        problem: Option<String>,
    },
    Waiting {
        code: String,
        link: String,
        /// What is left of it, in milliseconds.
        left: u64,
    },
    Expired {
        code: String,
        link: String,
    },
    Paired {
        code: String,
        device: String,
    },
    Failed {
        problem: String,
        again: bool,
    },
}

#[derive(Clone, Debug)]
struct Code {
    code: String,
    link: String,
    token_hash: String,
    /// When it runs out by this window's clock: counted from what the workspace says is left.
    until: u64,
}

/// Each new code is a round of its own: Pair another phone, New code, Try again.
#[derive(Clone, Debug, Default)]
struct Round {
    number: u64,
    /// Its code was asked for: once, never again behind the person's back.
    asked: bool,
    code: Option<Code>,
    failed: Option<Failed>,
    /// The device that paired with it, by its name.
    paired: Option<String>,
    /// The workspace says it ran out.
    ran_out: bool,
}

#[derive(Clone, Debug, Default)]
struct Now {
    round: Round,
    letting: bool,
    let_problem: Option<String>,
    shut_problem: Option<String>,
}

/// Hears a device paired, by its id.
type OnPaired = Rc<dyn Fn(&str)>;

pub struct Pairing {
    workspace: Rc<Workspace>,
    scope: Scope,
    access: RefCell<Option<Watch<PhoneAccess>>>,
    now: State<Now>,
    ticks: Ticks,
    presses: Presses,
    on_paired: OnPaired,
}

impl Pairing {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope, on_paired: OnPaired) -> Rc<Pairing> {
        let pairing = Rc::new(Pairing {
            now: State::new(Now::default(), scope),
            access: RefCell::default(),
            ticks: Ticks::new(scope),
            presses: Presses::latest(),
            on_paired,
            scope: scope.clone(),
            workspace,
        });
        let read = keys::phone_access();
        let me = Rc::downgrade(&pairing);
        let known = pairing.workspace.reads().has(&read.key);
        let watch = pairing.workspace.reads().watch(&read, true, move || {
            if let Some(me) = me.upgrade() {
                me.scope.changed();
                me.step();
            }
        });
        *pairing.access.borrow_mut() = Some(watch);
        // Read afresh each time it opens, whatever was read before.
        if known {
            pairing.read_access();
        }
        pairing.step();
        pairing
    }

    fn read_access(&self) {
        let key = keys::phone_access().key;
        self.workspace.reads().refetch(&key, Lane::Immediate);
    }

    fn access(&self) -> Option<Rc<PhoneAccess>> {
        self.access.borrow().as_ref()?.data()
    }

    /// Makes this round's code once phones can reach the workspace, and asks after it until it is used or runs out.
    fn step(self: &Rc<Pairing>) {
        let reachable = self.access().is_some_and(|access| access.origin.is_some());
        if !reachable || self.now.read(|now| now.round.asked) {
            return;
        }
        let number = self.now.update(|now| {
            now.round.asked = true;
            now.round.number
        });
        let making = self
            .workspace
            .calls()
            .call::<calls::CreatePairingCode>(NoPayload);
        let me = Rc::downgrade(self);
        self.scope.detach(async move {
            let made = making.await;
            let Some(this) = me.upgrade() else { return };
            match made {
                Err(failed) => this.in_round(number, |round| round.failed = Some(failed)),
                Ok(made) => {
                    let code = Code {
                        until: this.scope.now() + u64::try_from(made.left).unwrap_or_default(),
                        code: made.code,
                        link: made.link,
                        token_hash: made.token_hash,
                    };
                    let hash = code.token_hash.clone();
                    this.in_round(number, |round| round.code = Some(code));
                    this.ticks.at(Pace::Seconds);
                    let scope = this.scope.clone();
                    drop(this);
                    ask_after(me, scope, number, hash).await;
                }
            }
        });
    }

    fn in_round(&self, number: u64, change: impl FnOnce(&mut Round)) {
        self.now.update_if(|now| {
            let there = now.round.number == number;
            if there {
                change(&mut now.round);
            }
            there
        });
    }

    /// Another code: Pair another phone, New code, Try again.
    pub fn again(self: &Rc<Pairing>) {
        self.now.update(|now| {
            now.round = Round {
                number: now.round.number + 1,
                ..Round::default()
            };
        });
        self.ticks.at(Pace::Never);
        self.read_access();
        self.step();
    }

    /// What the workspace says of its phones now, as a press or its answer has it.
    fn put_access(&self, access: Option<PhoneAccess>) {
        let key = keys::phone_access().key;
        self.workspace
            .reads()
            .set::<PhoneAccess>(&key, move |_| access);
    }

    /// Lets phones in to this computer: under way at once.
    pub fn let_in(self: &Rc<Pairing>) {
        if self.now.read(|now| now.letting) {
            return;
        }
        self.now.update(|now| {
            now.letting = true;
            now.let_problem = None;
        });
        let sending = self
            .workspace
            .calls()
            .call::<calls::SetPhoneAccess>(access_payload(true));
        let me = Rc::downgrade(self);
        self.scope.detach(async move {
            let said = sending.await;
            let Some(this) = me.upgrade() else { return };
            this.now.update(|now| {
                now.letting = false;
                now.let_problem = said.as_ref().err().map(problem_of);
            });
            if let Ok(access) = said {
                this.put_access(Some(access));
                this.step();
            }
        });
    }

    /// Stops letting phones in: closed at once, open again with the workspace's reason if it refuses.
    pub fn shut_out(self: &Rc<Pairing>) {
        let Some(was) = self.access().map(|access| (*access).clone()) else {
            return;
        };
        let (shows, kept, back) = (self.clone(), Rc::downgrade(self), Rc::downgrade(self));
        let closed = PhoneAccess {
            origin: None,
            on: false,
            ..was.clone()
        };
        let pressed = Pressed::new(
            move |_| {
                shows.now.update(|now| now.shut_problem = None);
                shows.put_access(Some(closed));
            },
            self.workspace
                .calls()
                .call::<calls::SetPhoneAccess>(access_payload(false)),
            move |failed, _| {
                if let Some(this) = back.upgrade() {
                    this.put_access(Some(was));
                    this.now
                        .update(|now| now.shut_problem = Some(problem_of(&failed)));
                }
            },
        )
        .kept(move |access, _| {
            if let Some(this) = kept.upgrade() {
                this.put_access(Some(access));
                this.again();
            }
        });
        self.presses
            .press(self.scope.runtime().spawn.as_ref(), pressed);
    }

    /// Whether phones are kept let in, the listener open or not (it may have failed to start): then it can be stopped.
    pub fn stoppable(&self) -> bool {
        self.access()
            .is_some_and(|access| access.on && access.switchable)
    }

    pub fn shut_problem(&self) -> Option<String> {
        self.now.read(|now| now.shut_problem.clone())
    }

    pub fn state(&self) -> Pair {
        let failed = self.access.borrow().as_ref().and_then(Watch::failed);
        let failing = |failed: &Failed| Pair::Failed {
            problem: problem_of(failed),
            again: !refused(failed),
        };
        if let Some(failed) = failed {
            return failing(&failed);
        }
        let Some(access) = self.access() else {
            return Pair::Making;
        };
        let now = self.now.get();
        if access.origin.is_none() {
            return Pair::Closed {
                switchable: access.switchable,
                letting: now.letting,
                problem: now.let_problem.clone(),
            };
        }
        let round = &now.round;
        if let Some(failed) = &round.failed {
            return failing(failed);
        }
        let Some(made) = &round.code else {
            return Pair::Making;
        };
        let (code, link) = (made.code.clone(), made.link.clone());
        match &round.paired {
            Some(device) => Pair::Paired {
                code,
                device: device.clone(),
            },
            // Out until the workspace itself says it ran out: a phone may pair in its last second.
            None if round.ran_out => Pair::Expired { code, link },
            None => Pair::Waiting {
                code,
                link,
                left: made.until.saturating_sub(self.scope.now()),
            },
        }
    }

    /// Where phones reach the workspace, in a line: this computer's by its name on the Wi-Fi. `anywhere`: where the relay
    /// is on too.
    pub fn reach(&self, anywhere: bool) -> Option<String> {
        let text = &words().app.connections.pairing;
        let origin = Url::parse(self.access()?.origin.as_ref()?).ok()?;
        let host = origin.host_str()?;
        Some(if host.ends_with(".local") {
            text.same_wifi(host, anywhere)
        } else {
            text.reach(host, anywhere)
        })
    }
}

fn access_payload(on: bool) -> SetPhoneAccessPayload {
    SetPhoneAccessPayload {
        command_id: command_id(),
        on,
        extra: Default::default(),
    }
}

/// Asks the workspace after a round's code until a phone uses it, it runs out, or another takes its place.
async fn ask_after(me: Weak<Pairing>, scope: Scope, number: u64, token_hash: String) {
    loop {
        let Some(this) = me.upgrade() else { return };
        if this.now.read(|now| now.round.number != number) {
            return;
        }
        let asking =
            this.workspace
                .calls()
                .call::<calls::GetPairingStatus>(GetPairingStatusPayload {
                    token_hash: token_hash.clone(),
                    ..GetPairingStatusPayload::default()
                });
        drop(this);
        let status = asking.await;
        let Some(this) = me.upgrade() else { return };
        match status {
            Ok(PairingStatus::Paired(paired)) => {
                this.in_round(number, |round| {
                    round.paired = Some(paired.device.name.clone());
                });
                this.ticks.at(Pace::Never);
                return (this.on_paired)(&paired.device.device_id);
            }
            Ok(PairingStatus::Expired(_)) => {
                this.ticks.at(Pace::Never);
                return this.in_round(number, |round| round.ran_out = true);
            }
            _ => {}
        }
        drop(this);
        scope.sleep(STATUS_EVERY).await;
    }
}
