//! Where Althar shows while the person is in another app, as Settings shows and changes it (`useEdgePlace.ts`, `edge.ts`):
//! round a Mac's notch or in its menu bar, where the notch leaves a choice; else wherever the system has room. The
//! computer says which as Settings opens and each time it does again, since a screen with a notch comes and goes. A new
//! choice shows at once; one the app can't keep, still the latest, goes back to the last kept, and the view says so.

use std::rc::Rc;

use crate::host::{EdgePlace, EdgeRoom, Hosted, Platform};
use crate::model::{Scope, State};

/// Where Althar shows on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Island,
    MenuBesideNotch,
    MenuBar,
    WindowsTray,
    LinuxTray,
    WindowOnly,
}

impl Spot {
    pub fn of(platform: Platform, room: EdgeRoom, place: EdgePlace) -> Spot {
        match platform {
            Platform::Mac if !room.notch => Spot::MenuBar,
            Platform::Mac if place == EdgePlace::Menu => Spot::MenuBesideNotch,
            Platform::Mac => Spot::Island,
            _ if !room.tray => Spot::WindowOnly,
            Platform::Windows => Spot::WindowsTray,
            Platform::Linux => Spot::LinuxTray,
        }
    }

    /// Whether the person chooses where it shows there: only round a notch or beside it.
    pub fn choosing(self) -> bool {
        matches!(self, Spot::Island | Spot::MenuBesideNotch)
    }
}

struct Inner {
    room: EdgeRoom,
    place: EdgePlace,
    kept: EdgePlace,
    failed: bool,
    made: u64,
    /// Choices not yet kept or refused: while any is, what the computer says is from before it.
    pending: u64,
}

pub struct EdgePlaceModel {
    host: Hosted,
    state: State<Option<Inner>>,
}

impl EdgePlaceModel {
    pub fn new(host: Hosted, scope: &Scope) -> Rc<EdgePlaceModel> {
        let model = Rc::new(EdgePlaceModel {
            host,
            state: State::new(None, scope),
        });
        model.look();
        model
    }

    /// Asks the computer again, as Settings opens.
    pub fn look(&self) {
        let Some((room, place)) = self.host.edge() else {
            return;
        };
        self.state.update(|state| match state {
            Some(state) => {
                state.room = room;
                if state.pending == 0 {
                    (state.place, state.kept) = (place, place);
                }
            }
            None => {
                *state = Some(Inner {
                    room,
                    place,
                    kept: place,
                    failed: false,
                    made: 0,
                    pending: 0,
                });
            }
        });
    }

    /// Where it shows; none where the computer doesn't say.
    pub fn spot(&self) -> Option<Spot> {
        self.state.read(|state| {
            let state = state.as_ref()?;
            Some(Spot::of(self.host.platform(), state.room, state.place))
        })
    }

    pub fn failed(&self) -> bool {
        self.state
            .read(|state| state.as_ref().is_some_and(|state| state.failed))
    }

    pub fn choose(&self, place: EdgePlace) {
        let made = self.state.update(|state| {
            let state = state.as_mut()?;
            state.made += 1;
            state.pending += 1;
            state.place = place;
            state.failed = false;
            Some(state.made)
        });
        let Some(made) = made else {
            return;
        };
        let (keeping, state) = (self.host.set_edge(place), self.state.clone());
        self.state.scope().detach(async move {
            let kept = keeping.await;
            state.update(|state| {
                let Some(state) = state else {
                    return;
                };
                state.pending -= 1;
                if state.made != made {
                    return;
                }
                if kept {
                    state.kept = place;
                } else {
                    state.place = state.kept;
                    state.failed = true;
                }
            });
        });
    }
}
