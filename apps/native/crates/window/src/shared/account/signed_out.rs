//! Signed out of Althar without choosing to, wherever the window is (the renderer's `shared/account/SignedOutLine.tsx`):
//! why, until the person puts it aside. Only in this computer's own window, whose account it is.

use std::rc::Rc;

use althar_client::reads::{Watch, keys};
use althar_client::{Pressed, Presses, Workspace, command_id};
use althar_contract::{CloudAccount, CloudEndedWhy, PutCloudEndingAsidePayload, calls};

use crate::model::{Scope, State};

/// What signed them out, where the runtime knows and this client does too.
pub fn known_why(why: &CloudEndedWhy) -> Option<&CloudEndedWhy> {
    (!matches!(why, CloudEndedWhy::Unknown(_))).then_some(why)
}

pub struct SignedOut {
    workspace: Rc<Workspace>,
    account: Watch<CloudAccount>,
    aside: State<bool>,
    presses: Presses,
}

impl SignedOut {
    /// Read from [`SignedOut::set_shown`] on.
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> SignedOut {
        let told = scope.clone();
        let account = workspace
            .reads()
            .watch(&keys::cloud_account(), false, move || told.changed());
        SignedOut {
            workspace,
            account,
            aside: State::new(false, scope),
            presses: Presses::new(),
        }
    }

    pub fn set_shown(&self, shown: bool) {
        self.account.set_shown(shown);
    }

    /// Why they were signed out, while it is to be said: none signed in, or once put aside.
    pub fn why(&self) -> Option<CloudEndedWhy> {
        let account = self.account.data()?;
        let ended = account
            .ended
            .as_ref()
            .filter(|_| account.person.is_none())?;
        (!ended.aside && !*self.aside.get()).then(|| ended.why.clone())
    }

    /// Put aside: it goes at once, and comes back where the runtime didn't keep it. The account still says it.
    pub fn put_aside(&self) {
        let (shown, back) = (self.aside.clone(), self.aside.clone());
        let send =
            self.workspace
                .calls()
                .call::<calls::PutCloudEndingAside>(PutCloudEndingAsidePayload {
                    command_id: command_id(),
                    ..Default::default()
                });
        self.presses.press(
            self.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| shown.update(|aside| *aside = true),
                send,
                move |_, _| back.update(|aside| *aside = false),
            ),
        );
    }
}
