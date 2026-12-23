//! Dictation's settings (`useDictationSettings.ts`): the microphone it hears (kept, and the one the recorder opens),
//! whether the system lets Althar use one, and the speech model on disk, which Remove takes away; the next dictation
//! brings it down again. Read from this computer's dictation, again whenever it says the model came, stopped, or went,
//! and as the window comes back to the front, as from the system's settings, where the microphone may have been turned
//! on (DEV-142).

use std::rc::Rc;

use althar_client::dictation::{Dictates, Going, Microphone, SettingsPane, Standing};

use crate::model::{Scope, State};
use crate::shared::computers::polled::Again;
use crate::shared::dictation::microphones::{choose, chosen, to_use};
use crate::state::Saved;

#[derive(Default)]
struct Inner {
    /// None until it is read.
    standing: Option<Standing>,
    there: Vec<Microphone>,
    removing: bool,
    failed: bool,
    reads: u64,
}

pub struct DictationSettingsModel {
    host: Rc<dyn Dictates>,
    saved: Saved,
    state: State<Inner>,
    /// Reads the microphones again while they show: one plugged in is listed without the window left and come back to.
    again: Again,
}

/// How often the microphones there are is looked at again, in milliseconds. A browser is told; no one way tells it here.
const LOOKED_AT: u64 = 3_000;

impl DictationSettingsModel {
    pub fn new(host: Rc<dyn Dictates>, saved: Saved, scope: &Scope) -> Rc<DictationSettingsModel> {
        let model = Rc::new(DictationSettingsModel {
            state: State::new(Inner::default(), scope),
            again: Again::new(LOOKED_AT, scope),
            host,
            saved,
        });
        model.read();
        let (going, listening) = (model.host.listen(), Rc::downgrade(&model));
        scope.detach(async move {
            while let Ok(going) = going.recv().await {
                let Some(model) = listening.upgrade() else {
                    return;
                };
                model.hear(&going);
            }
        });
        model
    }

    /// How far a download is, shown as it says so; the first word of one started elsewhere, and anything else, reads
    /// how it all stands again.
    fn hear(&self, going: &Going) {
        if let Going::Progress { got, .. } = going {
            let known = self.state.update_if(|state| {
                let standing = state.standing.as_mut().filter(|now| now.downloading);
                standing.map(|now| now.model.got = *got).is_some()
            });
            if known {
                return;
            }
        }
        self.read();
    }

    /// Reads how it stands, and the microphones there are: a read that ends after a later one began is dropped.
    pub fn read(&self) {
        let mine = self.state.quietly(|state| {
            state.reads += 1;
            state.reads
        });
        let (standing, there) = (self.host.standing(), self.host.microphones());
        let state = self.state.clone();
        self.state.scope().detach(async move {
            let standing = standing.await;
            state.update_if(|state| {
                let current = state.reads == mine;
                if current {
                    state.standing = Some(standing);
                }
                current
            });
            let there = there.await;
            state.update_if(|state| {
                let current = state.reads == mine;
                if current {
                    state.there = there;
                }
                current
            });
        });
    }

    /// It shows, or no longer does.
    pub fn set_shown(self: &Rc<DictationSettingsModel>, shown: bool) {
        let model = Rc::downgrade(self);
        self.again.set(shown, move || {
            if let Some(model) = model.upgrade() {
                model.look();
            }
        });
    }

    /// Looks at the microphones there are, told only where they aren't those there were.
    fn look(&self) {
        let (there, state) = (self.host.microphones(), self.state.clone());
        self.state.scope().detach(async move {
            let there = there.await;
            state.update_if(|state| {
                let moved = state.there != there;
                if moved {
                    state.there = there;
                }
                moved
            });
        });
    }

    /// None until it is read.
    pub fn standing(&self) -> Option<Standing> {
        self.state.read(|state| state.standing.clone())
    }

    /// The microphones there are, and the one heard: none for the system's default.
    pub fn microphones(&self) -> (Vec<Microphone>, Option<String>) {
        let there = self.state.read(|state| state.there.clone());
        let heard = to_use(chosen(&self.saved).as_ref(), &there);
        (there, heard)
    }

    /// Has dictation hear another microphone; none for the system's default.
    pub fn choose(&self, id: Option<&str>) {
        self.state.update(|state| {
            let one = id.and_then(|id| state.there.iter().find(|one| one.id == id));
            choose(&self.saved, one);
        });
    }

    pub fn open_settings(&self) {
        let opening = self.host.open_settings(SettingsPane::Privacy);
        self.state.scope().detach(async move {
            opening.await;
        });
    }

    pub fn removing(&self) -> bool {
        self.state.read(|state| state.removing)
    }

    /// Remove didn't work.
    pub fn failed(&self) -> bool {
        self.state.read(|state| state.failed)
    }

    /// Removes the model, to free its space: busy from the press. That it went is heard, and read then.
    pub fn remove(&self) {
        if self.removing() {
            return;
        }
        self.state
            .update(|state| (state.removing, state.failed) = (true, false));
        let (removed, state) = (self.host.remove(), self.state.clone());
        self.state.scope().detach(async move {
            let failed = removed.await.is_err();
            state.update(|state| (state.removing, state.failed) = (false, failed));
        });
    }
}
