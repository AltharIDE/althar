//! The Feature flags menu, in a build from source only (the renderer's `features/featureFlags`): ⌘⌥⇧F (Ctrl+Alt+Shift+F
//! elsewhere) opens it, in any window of this computer's, and each flag is a switch, kept for the next launch and acted on
//! at once, in the runtime and in every window. A packaged app is never handed a way to change a flag, so there its
//! shortcut does nothing.

use std::rc::Rc;

use althar_client::{Failed, Pressed, Presses};
use futures_lite::future::FutureExt as _;

use crate::host::Hosted;
use crate::model::{Scope, State};

#[cfg(feature = "views")]
pub mod view;

/// Every flag Althar has, by name (`FEATURE_FLAGS`).
pub const FLAGS: [&str; 1] = ["accounts"];

#[derive(Clone, Debug, Default)]
struct Now {
    open: bool,
    /// What the person just switched, shown at once until the app has kept it.
    shown: Option<bool>,
    failed: bool,
}

/// The menu: whether it is open, and its switch.
pub struct FlagsModel {
    host: Hosted,
    scope: Scope,
    now: State<Now>,
    presses: Presses,
}

impl FlagsModel {
    pub fn new(host: Hosted, scope: &Scope) -> Rc<FlagsModel> {
        Rc::new(FlagsModel {
            host,
            scope: scope.clone(),
            now: State::new(Now::default(), scope),
            presses: Presses::latest(),
        })
    }

    pub fn open(&self) -> bool {
        self.now.read(|now| now.open)
    }

    /// Its shortcut: opened, or closed where it is open; whether this app has the menu.
    pub fn toggle(&self) -> bool {
        if !self.host.changes_flags() {
            return false;
        }
        self.now.update(|now| {
            now.open = !now.open;
            now.failed = false;
        });
        true
    }

    pub fn close(&self) {
        self.now.update(|now| now.open = false);
    }

    /// Whether Accounts is on, as the person left its switch.
    pub fn accounts(&self) -> bool {
        self.now
            .read(|now| now.shown)
            .unwrap_or_else(|| self.host.accounts())
    }

    /// The last change couldn't be kept.
    pub fn failed(&self) -> bool {
        self.now.read(|now| now.failed)
    }

    pub fn set_accounts(self: &Rc<FlagsModel>, on: bool) {
        let (shows, keeps, back) = (self.clone(), self.clone(), self.clone());
        let keeping = self.host.set_flag("accounts", on);
        let sending = async move {
            match keeping.await {
                true => Ok(()),
                false => Err(Failed::said("")),
            }
        };
        let pressed = Pressed::new(
            move |_| {
                shows.now.update(|now| {
                    now.failed = false;
                    now.shown = Some(on);
                });
            },
            sending.boxed_local(),
            move |_, _| {
                back.now.update(|now| {
                    now.shown = None;
                    now.failed = true;
                });
            },
        )
        .kept(move |_, _| keeps.now.update(|now| now.shown = None));
        self.presses
            .press(self.scope.runtime().spawn.as_ref(), pressed);
    }
}
