//! The agents this computer runs at once, as they stand (`shared/computers/usePlaces.ts`, `GetPlaces`): how many are at
//! work of the person's number, how many may work for now, fewer while it is under load, and why, and how many tasks
//! wait for one. Read every three seconds while something shows them, and never otherwise; each shares the one reading.
//! Moving the slider changes the number here at once ([`places_after`]), before the runtime says so.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::cache::Watch;
use althar_client::reads::keys;
use althar_contract::{Lane, Places};

use crate::model::{Scope, Task};

/// How often they are read again while they show, in milliseconds.
const EVERY: u64 = 3_000;

/// The places as one part of the window shows them.
pub struct PlacesModel {
    workspace: Rc<Workspace>,
    scope: Scope,
    showing: RefCell<Option<(Watch<Places>, Task)>>,
}

impl PlacesModel {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> PlacesModel {
        PlacesModel {
            workspace,
            scope: scope.clone(),
            showing: RefCell::default(),
        }
    }

    /// Something shows them, or no longer does.
    pub fn set_shown(&self, shown: bool) {
        if self.showing.borrow().is_some() == shown {
            return;
        }
        let showing = shown.then(|| {
            let (reads, scope, told) = (
                self.workspace.reads().clone(),
                self.scope.clone(),
                self.scope.clone(),
            );
            let read = keys::places();
            let watch = reads.watch(&read, true, move || told.changed());
            // As it opens it reads them again, whatever was last read.
            reads.refetch(&read.key, Lane::Background);
            let polling = self.scope.spawn(async move {
                loop {
                    scope.sleep(EVERY).await;
                    reads.refetch(&read.key, Lane::Background);
                }
            });
            (watch, polling)
        });
        *self.showing.borrow_mut() = showing;
    }

    /// None while nothing shows them, before the first reading, or where the workspace can't say, as an older one can't.
    pub fn places(&self) -> Option<Rc<Places>> {
        self.showing.borrow().as_ref()?.0.data()
    }
}

/// The places once the person's number is `count`, before the runtime says: as many may work as it says, unless fewer
/// were for now, which stay fewer while they are fewer than it.
pub fn places_after(was: &Places, count: i64) -> Places {
    let lowered = was.at_once < was.configured;
    let at_once = if lowered {
        was.at_once.min(count)
    } else {
        count
    };
    Places {
        configured: count,
        at_once,
        why: was.why.filter(|_| at_once < count),
        ..was.clone()
    }
}

/// What the person's changes of the number did to the places while they are on their way: how many are, the places
/// before the first, and the latest kept of them, by its place in their order.
#[derive(Default)]
struct Going {
    made: u64,
    count: usize,
    before: Option<Places>,
    kept: Option<(u64, i64)>,
}

/// The places moving with the person's number as they change it, and back where it wasn't kept.
#[derive(Clone, Default)]
pub struct PlacesMoved(Rc<RefCell<Going>>);

impl PlacesMoved {
    /// The number is `count` now: the places say so at once. Which change this is.
    pub fn moved(&self, workspace: &Workspace, count: i64) -> u64 {
        let (reads, key) = (workspace.reads(), keys::places().key);
        let at = {
            let mut going = self.0.borrow_mut();
            if going.count == 0 {
                going.before = reads.get::<Places>(&key).map(|places| (*places).clone());
                going.kept = None;
            }
            going.count += 1;
            going.made += 1;
            going.made
        };
        reads.set::<Places>(&key, |was| was.map(|was| places_after(was, count)));
        at
    }

    /// Change `at`, of the number to `count`, was answered: kept, or not. The latest not kept is taken back, to the
    /// latest that was, and the places are read again.
    pub fn answered(&self, workspace: &Workspace, at: u64, count: i64, was_kept: bool) {
        let back = {
            let mut going = self.0.borrow_mut();
            going.count -= 1;
            if was_kept {
                if going.kept.is_none_or(|(kept, _)| at > kept) {
                    going.kept = Some((at, count));
                }
                return;
            }
            if at != going.made {
                return;
            }
            let kept = going.kept;
            going.before.as_ref().map(|before| match kept {
                Some((_, number)) => places_after(before, number),
                None => before.clone(),
            })
        };
        let key = keys::places().key;
        if let Some(back) = back {
            workspace.reads().set::<Places>(&key, move |_| Some(back));
        }
        workspace.reads().refetch(&key, Lane::Immediate);
    }
}
