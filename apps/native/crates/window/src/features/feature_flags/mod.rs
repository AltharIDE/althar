//! The Feature flags menu, in a build from source only (the renderer's `FeatureFlagsMenu.tsx`): ⌘⌥⇧F (Ctrl+Alt+Shift+F
//! elsewhere) opens it, in any window of this computer's, and each flag is a switch, kept for the next launch and acted on
//! at once. A packaged app is never handed a way to change a flag, so this draws nothing there and its shortcut does
//! nothing.

#[cfg(feature = "views")]
pub mod view;

use std::cell::Cell;
use std::rc::Rc;

use crate::host::{Feature, Hosted};
use crate::model::{Scope, State};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Shown {
    open: bool,
    /// What the person just switched, shown at once until the app has kept it.
    pressed: Option<(Feature, bool)>,
    failed: bool,
}

pub struct FlagsModel {
    host: Hosted,
    shown: State<Shown>,
    /// Presses in the order they were made: only the latest one's answer counts.
    made: Rc<Cell<u64>>,
    scope: Scope,
}

impl FlagsModel {
    pub fn new(host: Hosted, scope: &Scope) -> Rc<FlagsModel> {
        Rc::new(FlagsModel {
            host,
            shown: State::new(Shown::default(), scope),
            made: Rc::default(),
            scope: scope.clone(),
        })
    }

    /// Its shortcut: opens it, or puts it away; whether there is one to open.
    pub fn toggle(&self) -> bool {
        if !self.host.changes_features() {
            return false;
        }
        self.shown.update(|shown| {
            *shown = Shown {
                open: !shown.open,
                ..Shown::default()
            }
        });
        true
    }

    pub fn close(&self) {
        self.shown.set(Shown::default());
    }

    pub fn is_open(&self) -> bool {
        self.shown.read(|shown| shown.open)
    }

    pub fn failed(&self) -> bool {
        self.shown.read(|shown| shown.failed)
    }

    pub fn on(&self, feature: Feature) -> bool {
        self.shown
            .read(|shown| shown.pressed)
            .filter(|(pressed, _)| *pressed == feature)
            .map_or_else(|| self.host.feature(feature), |(_, on)| on)
    }

    pub fn set(&self, feature: Feature, on: bool) {
        let at = self.made.get() + 1;
        self.made.set(at);
        self.shown.update(|shown| {
            shown.pressed = Some((feature, on));
            shown.failed = false;
        });
        let keeping = self.host.set_feature(feature, on);
        let (shown, made) = (self.shown.clone(), self.made.clone());
        self.scope.detach(async move {
            let kept = keeping.await;
            if made.get() == at {
                shown.update(|shown| {
                    shown.pressed = None;
                    shown.failed = !kept;
                });
            }
        });
    }
}
