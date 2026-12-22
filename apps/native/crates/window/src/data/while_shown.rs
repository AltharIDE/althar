//! A read asked for only while something shows it (TanStack Query's `enabled`): a watch that isn't shown is read too, behind
//! everything else, so what must not be asked at all, as the person's Althar account while accounts are off, has none.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::reads::{Read, Watch};
use althar_client::{Failed, Workspace};

use crate::model::Scope;

pub struct WhileShown<T: 'static> {
    workspace: Rc<Workspace>,
    scope: Scope,
    read: fn() -> Read<T>,
    watch: RefCell<Option<Watch<T>>>,
}

impl<T: 'static> WhileShown<T> {
    pub fn new(workspace: Rc<Workspace>, read: fn() -> Read<T>, scope: &Scope) -> WhileShown<T> {
        WhileShown {
            workspace,
            scope: scope.clone(),
            read,
            watch: RefCell::default(),
        }
    }

    /// Something shows it, or no longer does.
    pub fn set_shown(&self, shown: bool) {
        if self.watch.borrow().is_some() == shown {
            return;
        }
        let watch = shown.then(|| {
            let told = self.scope.clone();
            (self.workspace.reads()).watch(&(self.read)(), true, move || told.changed())
        });
        *self.watch.borrow_mut() = watch;
    }

    /// None while nothing shows it, or until it is read.
    pub fn data(&self) -> Option<Rc<T>> {
        self.watch.borrow().as_ref()?.data()
    }

    /// Why the last reading failed, where it did.
    pub fn failed(&self) -> Option<Failed> {
        self.watch.borrow().as_ref()?.failed()
    }
}
