//! Althar's settings, as Settings shows and changes them (the renderer's `useSetting`,
//! `features/settings/setting/useSetting.ts`): each of Althar's settings is a few lines on this, not a counter and a
//! take-back written out again. A change shows at once (`Presses`); where the runtime can't keep it, and it is still the
//! latest change made here, what the runtime kept is read again, and the screen says so ([`Setting::failed`]). A read
//! begun before a change waits for its answer, so it never shows what was there before it.

use std::rc::Rc;

use althar_client::reads::{Read, Watch, keys};
use althar_client::{Failed, Pressed, Presses, Workspace};
use althar_contract::{AppSettings, Lane};
use futures_lite::future::{BoxedLocal, FutureExt as _};

use crate::model::{Scope, State};

/// Althar's settings, read while a screen shows them, and changed through it.
pub struct Setting {
    workspace: Rc<Workspace>,
    read: Read<AppSettings>,
    watch: Watch<AppSettings>,
    failed: State<bool>,
    /// Changes in the order they were made: only the latest failing reads again.
    presses: Presses,
}

impl Setting {
    /// The settings of `workspace`, watched for a screen on `scope`, which is told as they move.
    pub fn new(workspace: Rc<Workspace>, scope: &Scope, shown: bool) -> Setting {
        let read = keys::settings();
        let told = scope.clone();
        let watch = workspace
            .reads()
            .watch(&read, shown, move || told.changed());
        Setting {
            failed: State::new(false, scope),
            presses: Presses::latest(),
            workspace,
            read,
            watch,
        }
    }

    /// None until they are read.
    pub fn settings(&self) -> Option<Rc<AppSettings>> {
        self.watch.data()
    }

    /// The last change couldn't be kept.
    pub fn failed(&self) -> bool {
        *self.failed.get()
    }

    /// The screen shows, or is kept hidden.
    pub fn set_shown(&self, shown: bool) {
        self.watch.set_shown(shown);
    }

    /// Shows the settings as `next` has them, and keeps it by `send` (the setting's own command, made with
    /// `Calls::call`, which goes only once this has shown it); `kept` follows once the runtime has it.
    pub fn change(
        &self,
        next: impl FnOnce(&AppSettings) -> AppSettings + 'static,
        send: BoxedLocal<Result<(), Failed>>,
        kept: Option<Box<dyn FnOnce()>>,
    ) {
        let reads = self.workspace.reads().clone();
        let key = self.read.key.clone();
        let failed = self.failed.clone();
        let back_reads = reads.clone();
        let back_key = key.clone();
        let back_failed = self.failed.clone();
        let hold = reads.hold(&key);
        let send = async move {
            let answer = send.await;
            drop(hold);
            answer
        }
        .boxed_local();
        let mut pressed = Pressed::new(
            move |_| {
                reads.set::<AppSettings>(&key, |was| was.map(next));
                failed.update_if(|failed| std::mem::replace(failed, false));
            },
            send,
            move |_, _| {
                // Not the opposite of what was asked: what the runtime kept, as it says.
                back_reads.refetch(&back_key, Lane::Immediate);
                back_failed.update_if(|failed| !std::mem::replace(failed, true));
            },
        );
        if let Some(kept) = kept {
            pressed = pressed.kept(move |(), _| kept());
        }
        self.presses
            .press(self.workspace.runtime().spawn.as_ref(), pressed);
    }
}
