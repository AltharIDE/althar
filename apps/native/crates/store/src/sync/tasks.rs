//! The driver's tasks, each of which it may stop (`Task::abort`), and all of which stop as it does (`Tasks::close`): an
//! Effect scope's forked fibers, in small. A task stopped is dropped there and then, so whatever it held is let go
//! before `abort` returns, as an interrupted fiber's finalizers run before `Fiber.interrupt` is done; one that stops
//! itself goes as its turn ends. And a signal a task is told once, which any number wait on (`Signal`, a `Deferred`).

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll, Waker};

use futures_lite::future::{BoxedLocal, FutureExt};
use indexmap::IndexMap;

use super::runtime::Spawn;

/// A task, as it runs: its future until it ends or is stopped.
struct Slot {
    future: RefCell<Option<BoxedLocal<()>>>,
    aborted: Cell<bool>,
    waker: RefCell<Option<Waker>>,
}

impl Slot {
    fn abort(&self) {
        self.aborted.set(true);
        // Dropped now, unless it is the one running, which goes as its turn ends.
        let future = match self.future.try_borrow_mut() {
            Ok(mut future) => future.take(),
            Err(_) => None,
        };
        drop(future);
        if let Some(waker) = self.waker.borrow_mut().take() {
            waker.wake();
        }
    }
}

/// A task the driver may stop.
#[derive(Clone)]
pub struct Task {
    slot: Rc<Slot>,
}

impl Task {
    /// Stops it, if it still runs.
    pub fn abort(&self) {
        self.slot.abort();
    }

    /// Whether it ended, or was stopped.
    pub fn is_done(&self) -> bool {
        self.slot.aborted.get()
            || self
                .slot
                .future
                .try_borrow()
                .is_ok_and(|future| future.is_none())
    }
}

struct Running {
    next: u64,
    tasks: IndexMap<u64, Rc<Slot>>,
    closed: bool,
}

/// Every task the driver runs, stopped together as it closes.
#[derive(Clone)]
pub struct Tasks {
    spawn: Rc<dyn Spawn>,
    running: Rc<RefCell<Running>>,
}

impl Tasks {
    pub fn new(spawn: Rc<dyn Spawn>) -> Tasks {
        Tasks {
            spawn,
            running: Rc::new(RefCell::new(Running {
                next: 0,
                tasks: IndexMap::new(),
                closed: false,
            })),
        }
    }

    /// Runs a task until it ends, is stopped, or every task closes; once closed, none starts.
    pub fn spawn(&self, future: impl Future<Output = ()> + 'static) -> Task {
        let slot = Rc::new(Slot {
            future: RefCell::new(None),
            aborted: Cell::new(false),
            waker: RefCell::new(None),
        });
        let id = {
            let mut running = self.running.borrow_mut();
            if running.closed {
                slot.aborted.set(true);
                return Task { slot };
            }
            running.next += 1;
            let id = running.next;
            running.tasks.insert(id, slot.clone());
            id
        };
        *slot.future.borrow_mut() = Some(future.boxed_local());
        self.spawn.spawn(Box::pin(Run {
            slot: slot.clone(),
            id,
            running: Rc::downgrade(&self.running),
        }));
        Task { slot }
    }

    /// Every task stops, the last started first, and none starts after.
    pub fn close(&self) {
        let tasks = {
            let mut running = self.running.borrow_mut();
            running.closed = true;
            std::mem::take(&mut running.tasks)
        };
        for slot in tasks.values().rev() {
            slot.abort();
        }
    }

    pub fn is_closed(&self) -> bool {
        self.running.borrow().closed
    }
}

/// A task as the executor runs it.
struct Run {
    slot: Rc<Slot>,
    id: u64,
    running: Weak<RefCell<Running>>,
}

impl Run {
    fn end(&self) -> Poll<()> {
        let future = self.slot.future.borrow_mut().take();
        drop(future);
        if let Some(running) = self.running.upgrade() {
            running.borrow_mut().tasks.shift_remove(&self.id);
        }
        Poll::Ready(())
    }
}

impl Future for Run {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.slot.aborted.get() {
            return self.end();
        }
        *self.slot.waker.borrow_mut() = Some(cx.waker().clone());
        let done = {
            let mut future = self.slot.future.borrow_mut();
            match future.as_mut() {
                None => true,
                Some(future) => future.as_mut().poll(cx).is_ready(),
            }
        };
        if done || self.slot.aborted.get() {
            self.end()
        } else {
            Poll::Pending
        }
    }
}

/// Something told once, which any number wait on: a read's end, say.
pub(crate) struct Signal<T> {
    value: RefCell<Option<T>>,
    wakers: RefCell<Vec<Waker>>,
}

impl<T: Clone> Signal<T> {
    pub(crate) fn new() -> Rc<Signal<T>> {
        Rc::new(Signal {
            value: RefCell::new(None),
            wakers: RefCell::new(Vec::new()),
        })
    }

    /// Tells whoever waits; told already, it changes nothing.
    pub(crate) fn tell(&self, value: T) {
        {
            let mut held = self.value.borrow_mut();
            if held.is_some() {
                return;
            }
            *held = Some(value);
        }
        for waker in std::mem::take(&mut *self.wakers.borrow_mut()) {
            waker.wake();
        }
    }

    /// What it was told, once it is.
    pub(crate) async fn wait(self: Rc<Self>) -> T {
        std::future::poll_fn(|cx| match &*self.value.borrow() {
            Some(value) => Poll::Ready(value.clone()),
            None => {
                self.wakers.borrow_mut().push(cx.waker().clone());
                Poll::Pending
            }
        })
        .await
    }
}
