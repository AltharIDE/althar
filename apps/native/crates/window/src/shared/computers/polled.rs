//! A read of the workspace's computers, read again every three seconds while something shows it and never otherwise:
//! how hard its computer works, its agents, its workers. What reads the same shares the one reading.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::reads::Read;
use althar_client::reads::cache::Watch;
use althar_client::{Failed, Workspace};
use althar_contract::Lane;

use crate::model::{Scope, Task};

/// How often it is read again while it shows, in milliseconds.
pub const EVERY: u64 = 3_000;

pub struct Polled<T: 'static> {
    workspace: Rc<Workspace>,
    scope: Scope,
    read: fn() -> Read<T>,
    showing: RefCell<Option<(Watch<T>, Task)>>,
}

impl<T: 'static> Polled<T> {
    pub fn new(workspace: Rc<Workspace>, read: fn() -> Read<T>, scope: &Scope) -> Polled<T> {
        Polled {
            workspace,
            scope: scope.clone(),
            read,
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

    /// None while nothing shows it, before the first reading, or where the workspace can't say, as an older one can't.
    pub fn data(&self) -> Option<Rc<T>> {
        self.showing.borrow().as_ref()?.0.data()
    }

    /// Why the last reading failed, where it did.
    pub fn failed(&self) -> Option<Failed> {
        self.showing.borrow().as_ref()?.0.failed()
    }

    pub fn reading(&self) -> bool {
        (self.showing.borrow().as_ref()).is_some_and(|(watch, _)| watch.reading())
    }

    /// Reads it again now, as Try again does.
    pub fn again(&self) {
        let read = (self.read)();
        self.workspace.reads().refetch(&read.key, Lane::Immediate);
    }
}

/// Something done again and again for as long as it is wanted: a read whose answer isn't whole yet.
pub struct Again {
    scope: Scope,
    every: u64,
    going: RefCell<Option<Task>>,
}

impl Again {
    /// Each `every` milliseconds, once it is wanted.
    pub fn new(every: u64, scope: &Scope) -> Again {
        Again {
            scope: scope.clone(),
            every,
            going: RefCell::default(),
        }
    }

    /// Does `it` again until it is no longer wanted; wanted already, it goes on as it was.
    pub fn set(&self, wanted: bool, it: impl Fn() + 'static) {
        let mut going = self.going.borrow_mut();
        if !wanted {
            *going = None;
        } else if going.is_none() {
            let (scope, every) = (self.scope.clone(), self.every);
            *going = Some(self.scope.spawn(async move {
                loop {
                    scope.sleep(every).await;
                    it();
                }
            }));
        }
    }
}
