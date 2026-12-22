//! A read made again every few seconds while something shows it, and never otherwise; everything that shows it shares the
//! one reading.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::cache::{Read, Watch};
use althar_contract::Lane;

use crate::model::{Scope, Task};

/// How often a computer's readings are made again while they show, in milliseconds.
pub const EVERY: u64 = 3_000;

pub struct Polled<T: 'static> {
    workspace: Rc<Workspace>,
    scope: Scope,
    read: Rc<dyn Fn() -> Read<T>>,
    showing: RefCell<Option<(Watch<T>, Task)>>,
}

impl<T: Clone + PartialEq + 'static> Polled<T> {
    pub fn new(
        workspace: Rc<Workspace>,
        read: impl Fn() -> Read<T> + 'static,
        scope: &Scope,
    ) -> Polled<T> {
        Polled {
            workspace,
            scope: scope.clone(),
            read: Rc::new(read),
            showing: RefCell::default(),
        }
    }

    /// Something shows it, or no longer does.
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
            let read = (self.read)();
            let watch = reads.watch(&read, true, move || told.changed());
            // As it opens it is read again, whatever was last read.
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

    /// None while nothing shows it, before the first reading, or where the workspace can't say.
    pub fn data(&self) -> Option<Rc<T>> {
        self.showing.borrow().as_ref()?.0.data()
    }
}
