//! What pairs a phone with the window's workspace (`usePairing.ts`): whether phones reach the workspace, letting them in
//! where this window can, a code made as it opens and asked after until a phone uses it or its five minutes run out, and
//! the phones paired. Every press shows its result at once; the workspace catches up behind, and a refusal comes back in
//! the window's words for its code.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use althar_client::reads::{Heard, Place, touches};
use althar_client::{Failed, Workspace, command_id, refusal_of};
use althar_contract::{
    GetPairingStatusPayload, ListClientDevicesPayload, NoPayload, PairingStatus, PhoneAccess,
    RegisteredClient, RegisteredClientRole, RevokeConnectionDevicePayload, SetPhoneAccessPayload,
    calls,
};
use althar_words::words;
use jiff::ToSpan as _;
use jiff::tz::TimeZone;

use crate::model::{Scope, State, Task};
use crate::shared::ticks::{Pace, Ticks};
use crate::shared::words::day_and_month;

/// How often a code is asked after, in milliseconds.
const STATUS_EVERY: u64 = 1_500;
/// The most pages of devices read, and how many a page holds.
const PAGES: usize = 10;
const PAGE: i64 = 100;

/// When a device paired, in words: Today, Yesterday, or the day.
pub fn paired_words(created_at: &str, now: jiff::Timestamp, zone: &TimeZone) -> String {
    let t = &words().app.connections.pairing;
    let Ok(at) = created_at.parse::<jiff::Timestamp>() else {
        return String::new();
    };
    let day = at.to_zoned_datetime(zone.clone()).date();
    let today = now.to_zoned_datetime(zone.clone()).date();
    if day == today {
        return t.today.to_owned();
    }
    if today.checked_sub(1.day()).is_ok_and(|before| before == day) {
        return t.yesterday.to_owned();
    }
    day_and_month(at, zone)
}

/// A refusal in the window's words; one that says nothing, as the workspace not answering.
fn problem_of(failed: &Failed) -> String {
    let said = failed.words();
    if said.is_empty() {
        words().app.connections.pairing.no_answer.to_owned()
    } else {
        said
    }
}

/// A refusal trying again won't change: this window may not make codes, or its workspace, being older, has none.
fn is_final(failed: &Failed) -> bool {
    refusal_of(failed.error()).is_some_and(|refusal| {
        ["Forbidden", "WorkspaceKeeps", "WorkspaceLacks"].contains(&refusal.name.as_str())
    })
}

/* ---- the phones paired ---- */

#[derive(Default)]
struct Paired {
    /// None until they are read.
    devices: Option<Vec<RegisteredClient>>,
    /// Paired while the window showed them.
    fresh: BTreeSet<String>,
    /// Taken off here: hidden until a fresh read no longer has them.
    removing: BTreeSet<String>,
    problem: Option<String>,
    /// Why they couldn't be read, where they never were.
    unread: Option<String>,
}

/// What the workspace has paired with a code: phones, and computers that connected the same way, which it doesn't tell
/// apart. Read again as its devices change.
pub struct PairedPhones {
    workspace: Rc<Workspace>,
    state: State<Paired>,
    /// Reads begun, in order: only the latest one's answer shows.
    begun: Rc<Cell<u64>>,
    listener: Cell<Option<u64>>,
    scope: Scope,
}

impl PairedPhones {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> Rc<PairedPhones> {
        let phones = Rc::new(PairedPhones {
            workspace,
            state: State::new(Paired::default(), scope),
            begun: Rc::default(),
            listener: Cell::new(None),
            scope: scope.clone(),
        });
        let weak = Rc::downgrade(&phones);
        phones
            .listener
            .set(Some(phones.workspace.feed().listen(move |heard| {
                let moved = match heard {
                    Heard::Changed { touching, .. } => touches(touching).contains(&Place::Devices),
                    // Read afresh, the workspace may say anything of them.
                    Heard::SnapshotRequired { .. } => true,
                    _ => false,
                };
                if moved && let Some(phones) = weak.upgrade() {
                    phones.read(None);
                }
            })));
        phones.read(None);
        phones
    }

    /// Reads them again; where that was for a removal, the device taken off shows again only if the workspace still has it.
    fn read(&self, removed: Option<String>) {
        let at = self.begun.get() + 1;
        self.begun.set(at);
        let (workspace, state, begun) = (
            self.workspace.clone(),
            self.state.clone(),
            self.begun.clone(),
        );
        self.scope.detach(async move {
            let read = devices(&workspace).await;
            if begun.get() != at && removed.is_none() {
                return;
            }
            state.update(|state| match read {
                Ok(devices) => {
                    if let Some(removed) = &removed {
                        state.removing.remove(removed);
                    }
                    if begun.get() == at {
                        state.devices = Some(devices);
                        state.unread = None;
                    } else if let Some(removed) = &removed {
                        // A later read is on its way: until it lands, the list in hand lets go of what was taken off.
                        if let Some(kept) = &mut state.devices {
                            kept.retain(|device| device.device_id != *removed);
                        }
                    }
                }
                // The list in hand still has what was taken off, so it stays hidden: the workspace took it off.
                Err(failed) => state.unread = Some(problem_of(&failed)),
            });
        });
    }

    /// None until they are read.
    pub fn devices(&self) -> Option<Vec<RegisteredClient>> {
        self.state.read(|state| {
            let devices = state.devices.as_ref()?;
            Some(
                devices
                    .iter()
                    .filter(|device| !state.removing.contains(&device.device_id))
                    .cloned()
                    .collect(),
            )
        })
    }

    /// The first one's name, as the relay's wire draws it.
    pub fn first_name(&self) -> Option<String> {
        Some(self.devices()?.into_iter().next()?.name)
    }

    /// Paired while the window showed them.
    pub fn is_fresh(&self, device_id: &str) -> bool {
        self.state.read(|state| state.fresh.contains(device_id))
    }

    /// Why one wasn't taken off, or why none could be read, rather than looking like a workspace with no phones.
    pub fn problem(&self) -> Option<String> {
        self.state.read(|state| {
            state
                .problem
                .clone()
                .or_else(|| state.unread.clone().filter(|_| state.devices.is_none()))
        })
    }

    /// A phone paired with a code of this window's.
    pub fn paired(&self, device_id: &str) {
        self.state.update(|state| {
            state.fresh.insert(device_id.to_owned());
        });
        self.read(None);
    }

    /// Takes one off: gone at once, and back, saying why, where the workspace kept it.
    pub fn remove(self: &Rc<Self>, device_id: &str) {
        let id = device_id.to_owned();
        self.state.update(|state| {
            state.problem = None;
            state.removing.insert(id.clone());
        });
        let phones = self.clone();
        self.scope.detach(async move {
            let done = phones
                .workspace
                .calls()
                .call::<calls::RevokeConnectionDevice>(RevokeConnectionDevicePayload {
                    command_id: command_id(),
                    device_id: id.clone(),
                    extra: Default::default(),
                })
                .await;
            match done {
                Ok(()) => phones.read(Some(id)),
                Err(failed) => phones.state.update(|state| {
                    state.removing.remove(&id);
                    state.problem = Some(problem_of(&failed));
                }),
            }
        });
    }
}

impl Drop for PairedPhones {
    fn drop(&mut self) {
        if let Some(listener) = self.listener.take() {
            self.workspace.feed().unlisten(listener);
        }
    }
}

/// What pairs with a code, and isn't taken off.
async fn devices(workspace: &Workspace) -> Result<Vec<RegisteredClient>, Failed> {
    let mut all = Vec::new();
    let mut after = None;
    for _ in 0..PAGES {
        let page = workspace
            .calls()
            .call::<calls::ListClientDevices>(ListClientDevicesPayload {
                after: after.take(),
                limit: Some(PAGE),
                extra: Default::default(),
            })
            .await?;
        all.extend(page.clients.into_iter().filter(|device| {
            device.role == RegisteredClientRole::Socket && device.revoked_at.is_none()
        }));
        match page.next {
            None => break,
            next => after = next,
        }
    }
    Ok(all)
}

/* ---- one pairing ---- */

/// A code the workspace made.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Code {
    code: String,
    link: String,
    token_hash: String,
    /// When it runs out, by this window's clock: counted from what the workspace says is left.
    until: u64,
}

/// Why a step failed, and whether trying again may help.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Why {
    problem: String,
    again: bool,
}

impl Why {
    fn of(failed: &Failed) -> Why {
        Why {
            problem: problem_of(failed),
            again: !is_final(failed),
        }
    }
}

#[derive(Default)]
struct Inner {
    access: Option<Result<PhoneAccess, Why>>,
    /// Each new code is a round of its own: Pair another phone, New code, Try again.
    round: u64,
    code: Option<Result<Code, Why>>,
    /// The name of the phone that used this round's code.
    device: Option<String>,
    ran_out: bool,
    letting: bool,
    let_problem: Option<String>,
    shut_problem: Option<String>,
}

/// What pairing shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Pairing {
    Making,
    /// Phones can't reach the workspace; `switchable` where this window can let them in.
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

/// One pairing, from opening to Done.
pub struct PairingModel {
    workspace: Rc<Workspace>,
    state: State<Inner>,
    on_paired: Box<dyn Fn(&str)>,
    /// Asks after the code out, until it is used or runs out.
    asking: RefCell<Option<Task>>,
    ticks: Ticks,
    scope: Scope,
}

impl PairingModel {
    /// `on_paired` hears the device a code of this window's paired.
    pub fn new(
        workspace: Rc<Workspace>,
        on_paired: impl Fn(&str) + 'static,
        scope: &Scope,
    ) -> Rc<PairingModel> {
        let model = Rc::new(PairingModel {
            workspace,
            state: State::new(Inner::default(), scope),
            on_paired: Box::new(on_paired),
            asking: RefCell::default(),
            ticks: Ticks::new(scope),
            scope: scope.clone(),
        });
        model.again();
        model
    }

    /// Reads whether phones reach it, and makes a code where they do.
    pub fn again(self: &Rc<Self>) {
        self.asking.take();
        self.ticks.at(Pace::Never);
        let round = self.state.update(|state| {
            state.round += 1;
            state.code = None;
            state.device = None;
            state.ran_out = false;
            if matches!(state.access, Some(Err(_))) {
                state.access = None;
            }
            state.round
        });
        let model = self.clone();
        self.scope.detach(async move {
            let read = model
                .workspace
                .calls()
                .call::<calls::GetPhoneAccess>(NoPayload)
                .await;
            model.reached(round, read.map_err(|failed| Why::of(&failed)));
        });
    }

    /// Phones reach it, or don't, as of a round: one overtaken says nothing.
    fn reached(self: &Rc<Self>, round: u64, access: Result<PhoneAccess, Why>) {
        let open = self.state.update(|state| {
            if state.round != round {
                return false;
            }
            let open = matches!(&access, Ok(access) if access.origin.is_some());
            state.access = Some(access);
            open
        });
        if open {
            self.make(round);
        }
    }

    /// Makes a code, once for its round, never again behind the person's back.
    fn make(self: &Rc<Self>, round: u64) {
        let model = self.clone();
        self.scope.detach(async move {
            let made = model
                .workspace
                .calls()
                .call::<calls::CreatePairingCode>(NoPayload)
                .await;
            let code = made
                .map(|made| Code {
                    until: model.scope.now() + u64::try_from(made.left).unwrap_or(0),
                    code: made.code,
                    link: made.link,
                    token_hash: made.token_hash,
                })
                .map_err(|failed| Why::of(&failed));
            let out = code.as_ref().ok().map(|code| code.token_hash.clone());
            let current = model.state.update(|state| {
                let current = state.round == round;
                if current {
                    state.code = Some(code);
                }
                current
            });
            if let Some(token_hash) = out.filter(|_| current) {
                model.ticks.at(Pace::Seconds);
                model.ask_after(round, token_hash);
            }
        });
    }

    /// Asks after a code until the workspace itself says it was used or ran out: a phone may pair in its last second, after
    /// this window's count reached 0.
    fn ask_after(self: &Rc<Self>, round: u64, token_hash: String) {
        let weak = Rc::downgrade(self);
        let scope = self.scope.clone();
        let asking = self.scope.spawn(async move {
            loop {
                let Some(model) = weak.upgrade() else {
                    return;
                };
                let status = model
                    .workspace
                    .calls()
                    .call::<calls::GetPairingStatus>(GetPairingStatusPayload {
                        token_hash: token_hash.clone(),
                        extra: Default::default(),
                    })
                    .await;
                let over = match status {
                    Ok(PairingStatus::Paired(paired)) => {
                        model.over(round, Some(paired.device.name.clone()));
                        (model.on_paired)(&paired.device.device_id);
                        true
                    }
                    Ok(PairingStatus::Expired(_)) => {
                        model.over(round, None);
                        true
                    }
                    // Still waiting, or not answered: asked again.
                    _ => false,
                };
                if over {
                    return;
                }
                drop(model);
                scope.sleep(STATUS_EVERY).await;
            }
        });
        *self.asking.borrow_mut() = Some(asking);
    }

    /// The round's code was used by the device named, or ran out.
    fn over(&self, round: u64, device: Option<String>) {
        self.ticks.at(Pace::Never);
        self.state.update(|state| {
            if state.round == round {
                state.ran_out = device.is_none();
                state.device = device;
            }
        });
    }

    pub fn shows(&self) -> Pairing {
        let now = self.scope.now();
        self.state.read(|state| {
            let failed = |why: &Why| Pairing::Failed {
                problem: why.problem.clone(),
                again: why.again,
            };
            let access = match &state.access {
                None => return Pairing::Making,
                Some(Err(why)) => return failed(why),
                Some(Ok(access)) => access,
            };
            if access.origin.is_none() {
                return Pairing::Closed {
                    switchable: access.switchable,
                    letting: state.letting,
                    problem: state.let_problem.clone(),
                };
            }
            let code = match &state.code {
                None => return Pairing::Making,
                Some(Err(why)) => return failed(why),
                Some(Ok(code)) => code,
            };
            match &state.device {
                Some(device) => Pairing::Paired {
                    code: code.code.clone(),
                    device: device.clone(),
                },
                None if state.ran_out => Pairing::Expired {
                    code: code.code.clone(),
                    link: code.link.clone(),
                },
                None => Pairing::Waiting {
                    code: code.code.clone(),
                    link: code.link.clone(),
                    left: code.until.saturating_sub(now),
                },
            }
        })
    }

    /// Where phones reach the workspace, in a line: this computer by its name on the Wi-Fi, and from anywhere where the
    /// relay is on.
    pub fn reach(&self, anywhere: bool) -> Option<String> {
        let t = &words().app.connections.pairing;
        let origin = self.state.read(|state| match &state.access {
            Some(Ok(access)) => access.origin.clone(),
            _ => None,
        })?;
        let host = host_of(&origin);
        Some(if host.ends_with(".local") {
            t.same_wifi(host, anywhere)
        } else {
            t.reach(host, anywhere)
        })
    }

    /// Whether it can stop letting phones in: wherever they are kept let in, the listener open or not.
    pub fn shuts_out(&self) -> bool {
        self.state.read(
            |state| matches!(&state.access, Some(Ok(access)) if access.on && access.switchable),
        )
    }

    pub fn shut_problem(&self) -> Option<String> {
        self.state.read(|state| state.shut_problem.clone())
    }

    fn set_access(&self, on: bool) -> impl Future<Output = Result<PhoneAccess, Failed>> + 'static {
        self.workspace
            .calls()
            .call::<calls::SetPhoneAccess>(SetPhoneAccessPayload {
                command_id: command_id(),
                on,
                extra: Default::default(),
            })
    }

    /// Lets phones in, and makes the code once they are.
    pub fn let_in(self: &Rc<Self>) {
        let round = self.state.update(|state| {
            if state.letting {
                return None;
            }
            state.letting = true;
            state.let_problem = None;
            Some(state.round)
        });
        let Some(round) = round else {
            return;
        };
        let (setting, model) = (self.set_access(true), self.clone());
        self.scope.detach(async move {
            let now = setting.await;
            model.state.update(|state| {
                state.letting = false;
                state.let_problem = now.as_ref().err().map(problem_of);
            });
            if let Ok(access) = now {
                model.reached(round, Ok(access));
            }
        });
    }

    /// Stops letting phones in: closed at once, open again with the workspace's reason if it refuses.
    pub fn shut_out(self: &Rc<Self>) {
        let was = self.state.update(|state| {
            state.shut_problem = None;
            let was = state.access.clone();
            if let Some(Ok(access)) = &mut state.access {
                access.on = false;
                access.origin = None;
            }
            was
        });
        let (setting, model) = (self.set_access(false), self.clone());
        self.scope.detach(async move {
            match setting.await {
                Ok(access) => {
                    model.asking.take();
                    model.ticks.at(Pace::Never);
                    model.state.update(|state| {
                        state.round += 1;
                        state.code = None;
                        state.device = None;
                        state.ran_out = false;
                        state.access = Some(Ok(access));
                    });
                }
                Err(failed) => model.state.update(|state| {
                    state.access = was;
                    state.shut_problem = Some(problem_of(&failed));
                }),
            }
        });
    }
}

/// The host an address names.
fn host_of(origin: &str) -> &str {
    let after = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    let authority = after.split(['/', '?', '#']).next().unwrap_or(after);
    match authority.strip_prefix('[') {
        // An IPv6 address, in its brackets.
        Some(_) => authority
            .find(']')
            .map_or(authority, |end| &authority[..=end]),
        None => authority.split(':').next().unwrap_or(authority),
    }
}
