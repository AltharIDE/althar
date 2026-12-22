//! An update ready to install, as the app says (`shared/window/useUpdate.ts`), for the quiet line in the window's bar and
//! About's: the version, whether Althar may restart into it now (not while work runs), and a restart the person asked for.
//! Nothing shows while one is looked for or downloads. The app says it as it stands each time it is read, and draws the
//! window again as it changes.

use std::rc::Rc;

use crate::host::Hosted;
use crate::model::{Scope, State};

/// What the app says of its update: only one that is ready, never the checking and downloading before.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateGlance {
    /// The version ready to install; none while there is none.
    pub ready: Option<String>,
    /// Work runs, so Althar won't restart into it now; it installs as Althar quits.
    pub working: bool,
    /// A restart the person asked for is under way.
    pub restarting: bool,
    /// Why the restart they asked for didn't happen.
    pub failed: Option<String>,
}

/// An update ready to install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    pub version: String,
    /// It can restart into it now.
    pub restarts: bool,
    pub restarting: bool,
    pub error: Option<String>,
}

pub struct UpdateModel {
    host: Hosted,
    checking: State<bool>,
    /// The version a restart was pressed for: shown as restarting at once, until the app says how it went.
    pressed: State<Option<String>>,
    scope: Scope,
}

impl UpdateModel {
    pub fn new(host: Hosted, scope: &Scope) -> Rc<UpdateModel> {
        Rc::new(UpdateModel {
            host,
            checking: State::new(false, scope),
            pressed: State::new(None, scope),
            scope: scope.clone(),
        })
    }

    /// None where there is no update ready, or the app doesn't update.
    pub fn ready(&self) -> Option<Ready> {
        let glance = self.host.update()?;
        let version = glance.ready?;
        let pressed = self
            .pressed
            .read(|pressed| pressed.as_ref() == Some(&version));
        Some(Ready {
            restarting: glance.restarting || pressed,
            // While work runs there is no Restart: the update installs as Althar quits.
            restarts: !glance.working,
            error: glance.failed.filter(|_| !pressed),
            version,
        })
    }

    /// Whether it can be looked for: only where the app updates.
    pub fn checks(&self) -> bool {
        self.host.update().is_some()
    }

    /// A check asked for here is under way.
    pub fn checking(&self) -> bool {
        self.checking.cloned()
    }

    /// Checks for a newer version now, as the app's menu does.
    pub fn check(&self) {
        if self.checking() || !self.checks() {
            return;
        }
        self.checking.set(true);
        let (looking, checking) = (self.host.check_update(), self.checking.clone());
        self.scope.detach(async move {
            looking.await;
            checking.set(false);
        });
    }

    /// Restarts into the one ready.
    pub fn restart(&self) {
        let Some(ready) = self.ready().filter(|ready| ready.restarts) else {
            return;
        };
        self.pressed.set(Some(ready.version));
        let (restarting, pressed) = (self.host.restart_into_update(), self.pressed.clone());
        self.scope.detach(async move {
            restarting.await;
            pressed.set(None);
        });
    }
}
