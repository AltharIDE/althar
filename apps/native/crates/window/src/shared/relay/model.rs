//! Reach this computer from anywhere, as the window shows it (the renderer's `shared/relay/useRelay.ts`): how the
//! workspace's relay stands, read again every few seconds while it connects and now and then otherwise, and its switch
//! and a new key, each shown at once and taken back with a line where the workspace refuses it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::reads::keys;
use althar_client::{Failed, Pressed, Presses, Workspace, command_id};
use althar_contract::{
    CloudAccount, Lane, NewRelayKeyPayload, RelayReach, RelayReachState, SetRelayReachPayload,
    calls,
};
use althar_words::dates;
use althar_words::words;
use futures_lite::future::BoxedLocal;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::data::while_shown::WhileShown;
use crate::model::{Scope, State, Task};
use crate::shared::words::day_and_month;

/// How often it is read again: often while it connects, so On comes as it links.
pub const CONNECTING_EVERY: u64 = 1_500;
pub const RESTING_EVERY: u64 = 10_000;

/// When a phone missed the workspace, as a person says it: "today at 8:12", or "on 5 Dec at 8:12".
pub fn missed_when(at: i64, now: Timestamp, zone: &TimeZone) -> String {
    let Ok(then) = Timestamp::from_millisecond(at) else {
        return String::new();
    };
    let text = &words().app.connections.relay;
    let there = then.to_zoned_datetime(zone.clone());
    let time = dates::time(there.time());
    if there.date() == now.to_zoned_datetime(zone.clone()).date() {
        return text.missed_today(&time);
    }
    text.missed_on(&day_and_month(then, zone), &time)
}

#[derive(Default)]
struct Held {
    /// As the latest press shows it, until the workspace answers it.
    pressed: Option<RelayReach>,
    /// What the workspace refused, said once under what was pressed.
    problem: Option<String>,
}

pub struct RelayModel {
    workspace: Rc<Workspace>,
    scope: Scope,
    reach: WhileShown<RelayReach>,
    account: WhileShown<CloudAccount>,
    held: State<Held>,
    presses: Presses,
    /// How many were made, so only the latest one's answer shows.
    made: Cell<u64>,
    signed_in: Cell<Option<bool>>,
    /// How often it is read again now, and what does.
    polling: RefCell<Option<(u64, Task)>>,
}

impl RelayModel {
    /// Nothing is read until it is shown.
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> Rc<RelayModel> {
        Rc::new(RelayModel {
            reach: WhileShown::new(workspace.clone(), keys::relay_reach, scope),
            account: WhileShown::new(workspace.clone(), keys::cloud_account, scope),
            workspace,
            scope: scope.clone(),
            held: State::new(Held::default(), scope),
            presses: Presses::new(),
            made: Cell::new(0),
            signed_in: Cell::new(None),
            polling: RefCell::default(),
        })
    }

    /// A screen shows it, or no longer does, as while accounts are off: nothing of it is read then.
    pub fn set_shown(&self, shown: bool) {
        self.reach.set_shown(shown);
        self.account.set_shown(shown);
        if !shown {
            *self.polling.borrow_mut() = None;
            return;
        }
        // Signing in turns it on, and signing out stops it: read again as either happens, not at the next round.
        let signed_in = self
            .account
            .data()
            .is_some_and(|account| account.person.is_some());
        let was = self.signed_in.replace(Some(signed_in));
        if was.is_some_and(|was| was != signed_in) {
            self.read_over();
        }
        self.poll();
    }

    fn poll(&self) {
        let connecting = self
            .now()
            .is_some_and(|reach| reach.state == RelayReachState::Connecting);
        let every = if connecting {
            CONNECTING_EVERY
        } else {
            RESTING_EVERY
        };
        let mut polling = self.polling.borrow_mut();
        if polling.as_ref().is_some_and(|(pace, _)| *pace == every) {
            return;
        }
        let (scope, reads) = (self.scope.clone(), self.workspace.reads().clone());
        let task = self.scope.spawn(async move {
            loop {
                scope.sleep(every).await;
                reads.refetch(&keys::relay_reach().key, Lane::Background);
            }
        });
        *polling = Some((every, task));
    }

    fn read_over(&self) {
        self.workspace
            .reads()
            .read_over(&keys::relay_reach().key, Lane::Immediate);
    }

    fn now(&self) -> Option<RelayReach> {
        let pressed = self.held.read(|held| held.pressed.clone());
        pressed.or_else(|| self.reach.data().map(|reach| (*reach).clone()))
    }

    /// How it stands; none until read, and where the workspace runs no relay of its own.
    pub fn reach(&self) -> Option<RelayReach> {
        self.now().filter(|reach| reach.switchable)
    }

    /// What the workspace refused of a press.
    pub fn problem(&self) -> Option<String> {
        self.held.read(|held| held.problem.clone())
    }

    /// Turns it on or off.
    pub fn set(self: &Rc<RelayModel>, on: bool) {
        let send = self
            .workspace
            .calls()
            .call::<calls::SetRelayReach>(SetRelayReachPayload {
                on,
                command_id: command_id(),
                ..Default::default()
            });
        self.press(
            move |reach| {
                reach.on = on;
                reach.why = None;
                reach.state = if on {
                    RelayReachState::Connecting
                } else {
                    RelayReachState::Off
                };
            },
            send,
        );
    }

    /// Makes it a new key, where another computer took its place with a copy of this one's.
    pub fn new_key(self: &Rc<RelayModel>) {
        let send = self
            .workspace
            .calls()
            .call::<calls::NewRelayKey>(NewRelayKeyPayload {
                command_id: command_id(),
                ..Default::default()
            });
        self.press(|reach| reach.state = RelayReachState::Connecting, send);
    }

    /// Shown as asked at once; the workspace's answer, or what it was before, once it comes.
    fn press(
        self: &Rc<RelayModel>,
        change: impl FnOnce(&mut RelayReach) + 'static,
        send: BoxedLocal<Result<RelayReach, Failed>>,
    ) {
        let (shown, kept, back) = (self.clone(), self.clone(), self.clone());
        let made = self.made.get() + 1;
        self.made.set(made);
        self.presses.press(
            self.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    let now = shown.now().map(|mut reach| {
                        reach.problem = None;
                        change(&mut reach);
                        reach
                    });
                    shown.held.update(|held| {
                        held.problem = None;
                        held.pressed = now;
                    });
                },
                send,
                move |failed, _| {
                    if back.made.get() == made {
                        back.held.update(|held| {
                            held.pressed = None;
                            held.problem = Some(failed.words());
                        });
                    }
                },
            )
            .kept(move |reach, _| {
                kept.workspace
                    .reads()
                    .set::<RelayReach>(&keys::relay_reach().key, |_| Some(reach));
                // One begun before the press would answer with what it was.
                kept.read_over();
                if kept.made.get() == made {
                    kept.held.update(|held| held.pressed = None);
                }
            }),
        );
    }
}
