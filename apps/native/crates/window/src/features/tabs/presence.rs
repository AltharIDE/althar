//! Where the person is looking in this window, said to their workspace (`SayPresence`), so the clients of their other
//! devices can hear it on the live lane: the task whose thread is on show, the project, or the home (the renderer's
//! `features/tabs/presence.ts`). Said once the screen on show has changed and painted, the latest of a quick run of them
//! alone; again whenever the watch starts listening, as it does after the connection broke, when the workspace has
//! forgotten it; and again well within the time a workspace keeps it ([`PRESENCE_LASTS`]), so it goes soon after the
//! window does, closed or not. Nothing here shows anyone's presence yet.
//!
//! What changes from the renderer:
//!
//! - [`Kept`] is a plain value here, not a store to subscribe to, so the owner of the kept screens is told they changed:
//!   [`Presence::kept_changed`] after each change to them.
//! - The feed's `rewatched` listener isn't wired by this module (`Feed::rewatched` takes a closure the owner may give
//!   `listening`): the owner calls [`Presence::listening`] whenever the watch starts listening.
//! - `sayPresence` returns a function that stops it; here it is dropping the [`Presence`].
//! - `PRESENCE_LASTS` isn't in `althar_contract` yet, so it is defined here (`packages/contracts/src/api/workspace.ts`).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use althar_client::Calls;
use althar_contract::{SayPresencePayload, calls};

use crate::model::{Scope, Task};
use crate::navigation::kept::Kept;
use crate::navigation::place::{At, Place};

/// How long a workspace keeps what it was told of where the person looks (ms): the contract's `PRESENCE_LASTS`.
pub const PRESENCE_LASTS: u64 = 60_000;

/// How long after a change it is said (ms): the renderer's `setTimeout(say, 0)`, which here is one tick, as a wait of none
/// on the runtime's clock is done at once, in the frame that shows the change.
pub const AFTER_FRAME: u64 = 1;

/// How often it is said again where it hasn't moved: three times in the time a workspace keeps it.
const AGAIN: u64 = PRESENCE_LASTS / 3;

fn payload_of(place: Option<&Place>) -> SayPresencePayload {
    let mut payload = SayPresencePayload::default();
    match place.map(|place| &place.at) {
        Some(At::Thread { thread_id }) => payload.thread_id = Some(thread_id.clone()),
        Some(At::Project { project_id, .. }) => payload.project_id = Some(project_id.clone()),
        _ => {}
    }
    payload
}

struct Inner {
    scope: Scope,
    calls: Calls,
    kept: Rc<RefCell<Kept>>,
    /// The key of the screen last said.
    said: RefCell<Option<String>>,
    due: RefCell<Option<Task>>,
}

impl Inner {
    fn say(&self) {
        self.due.borrow_mut().take();
        let (key, payload) = {
            let kept = self.kept.borrow();
            // Between one screen and the next, none is on show: the next is said as it shows.
            let Some(shown) = kept.shown() else { return };
            let place = kept
                .screens()
                .iter()
                .find(|screen| screen.key == shown)
                .map(|screen| &screen.place);
            (shown.to_owned(), payload_of(place))
        };
        *self.said.borrow_mut() = Some(key);
        // A place gone as it was said (a task removed) is said again with the next screen.
        let call = self.calls.call::<calls::SayPresence>(payload);
        self.scope.detach(async move {
            let _ = call.await;
        });
    }
}

/// Says where the person looks from now, as the window's screens change, until it is dropped.
pub struct Presence {
    inner: Option<Rc<Inner>>,
    _again: Option<Task>,
}

impl Presence {
    pub fn new(scope: &Scope, calls: &Calls, kept: Rc<RefCell<Kept>>) -> Presence {
        // A workspace from before presence hears none.
        if !calls.can_call(<calls::SayPresence as althar_contract::Call>::RULES.tag) {
            return Presence {
                inner: None,
                _again: None,
            };
        }
        let inner = Rc::new(Inner {
            scope: scope.clone(),
            calls: calls.clone(),
            kept,
            said: RefCell::new(None),
            due: RefCell::new(None),
        });
        say_later(&inner);
        let again = {
            let weak = Rc::downgrade(&inner);
            scope.spawn(async move {
                let scope = match weak.upgrade() {
                    Some(inner) => inner.scope.clone(),
                    None => return,
                };
                loop {
                    scope.sleep(AGAIN).await;
                    let Some(inner) = weak.upgrade() else { return };
                    say_later(&inner);
                }
            })
        };
        Presence {
            inner: Some(inner),
            _again: Some(again),
        }
    }

    /// The kept screens changed: where the one on show isn't the one said, it is said.
    pub fn kept_changed(&self) {
        let Some(inner) = &self.inner else { return };
        if inner.kept.borrow().shown() != inner.said.borrow().as_deref() {
            say_later(inner);
        }
    }

    /// The watch started listening, as it does again after the connection broke: said again.
    pub fn listening(&self) {
        if let Some(inner) = &self.inner {
            say_later(inner);
        }
    }
}

/// After the frame that shows it, and once for a run of screens shown one after another: the one on show then.
fn say_later(inner: &Rc<Inner>) {
    if inner.due.borrow().is_some() {
        return;
    }
    let weak: Weak<Inner> = Rc::downgrade(inner);
    let scope = inner.scope.clone();
    let sleeping = scope.clone();
    let task = scope.spawn(async move {
        sleeping.sleep(AFTER_FRAME).await;
        if let Some(inner) = weak.upgrade() {
            inner.say();
        }
    });
    *inner.due.borrow_mut() = Some(task);
}
