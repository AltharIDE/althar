//! Sends that go one after another, in the order they were made (a renderer hook's `queue.current = queue.current.then(…)`),
//! so the last thing the person chose is the one kept.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use futures_lite::future::{BoxedLocal, FutureExt};

use crate::model::Scope;

type Send = Box<dyn FnOnce() -> BoxedLocal<()>>;

/// Each of its works begins once the one before has ended. Clones share the queue.
#[derive(Clone)]
pub struct InTurn {
    scope: Scope,
    waiting: Rc<RefCell<VecDeque<Send>>>,
    going: Rc<Cell<bool>>,
}

impl InTurn {
    pub fn new(scope: &Scope) -> InTurn {
        InTurn {
            scope: scope.clone(),
            waiting: Rc::default(),
            going: Rc::default(),
        }
    }

    /// Makes `work` once those before it are done, and runs it to its end.
    pub fn then<W: Future<Output = ()> + 'static>(&self, work: impl FnOnce() -> W + 'static) {
        self.waiting
            .borrow_mut()
            .push_back(Box::new(move || work().boxed_local()));
        if self.going.replace(true) {
            return;
        }
        let (waiting, going) = (self.waiting.clone(), self.going.clone());
        self.scope.detach(async move {
            loop {
                let next = waiting.borrow_mut().pop_front();
                match next {
                    Some(work) => work().await,
                    None => break,
                }
            }
            going.set(false);
        });
    }
}
