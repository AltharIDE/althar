//! Where the person looks, said to the workspace the window is on as its screens change (`features/tabs/presence`), as
//! the renderer's `KeptScreens` says it for the one its client is on. Of another workspace gone to, the one before lets
//! it go in its time, as it does of a window parked behind another. A page that is none of its places (Settings, a web
//! page) says nothing: where the person was is let go the same way.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::Workspace;

use crate::features::tabs::presence::Presence;
use crate::model::Scope;
use crate::navigation::kept::Kept;
use crate::navigation::place::{At, Place};

/// The workspace told, and what it is told of.
pub struct Looks {
    workspace: Rc<Workspace>,
    kept: Rc<RefCell<Kept>>,
    presence: Rc<Presence>,
    rewatching: u64,
}

impl Looks {
    /// Tells `workspace` from now, first of `place`.
    pub fn new(workspace: Rc<Workspace>, place: Option<&Place>) -> Looks {
        let scope = Scope::new(workspace.runtime().clone(), || {});
        let kept = Rc::new(RefCell::new(Kept::default()));
        see(&mut kept.borrow_mut(), place);
        let presence = Rc::new(Presence::new(&scope, workspace.calls(), kept.clone()));
        let again = Rc::downgrade(&presence);
        let rewatching = workspace.feed().rewatched(move || {
            if let Some(presence) = again.upgrade() {
                presence.listening();
            }
        });
        Looks {
            workspace,
            kept,
            presence,
            rewatching,
        }
    }

    /// Whether it is this workspace that is told, as it is open now: one opened anew is another.
    pub fn tells(&self, workspace: &Rc<Workspace>) -> bool {
        Rc::ptr_eq(&self.workspace, workspace)
    }

    /// The place on show, where a screen of the workspace's own is.
    pub fn at(&self, place: Option<&Place>) {
        if see(&mut self.kept.borrow_mut(), place) {
            self.presence.kept_changed();
        }
    }
}

impl Drop for Looks {
    fn drop(&mut self) {
        self.workspace.feed().unrewatched(self.rewatching);
    }
}

/// Keeps `place` as the one on show; whether that changed it.
fn see(kept: &mut Kept, place: Option<&Place>) -> bool {
    let place = place.filter(|place| {
        matches!(
            place.at,
            At::Home { .. } | At::Project { .. } | At::Thread { .. }
        )
    });
    let was = kept.shown().map(str::to_owned);
    match (place, &was) {
        (Some(place), _) => kept.show(place),
        (None, Some(was)) => kept.hide(was),
        (None, None) => {}
    }
    kept.shown() != was.as_deref()
}
