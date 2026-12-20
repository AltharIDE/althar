//! An executor and a clock a test steps, as Effect's `TestClock` with its fibers: tasks run, in the order they are
//! woken, until none can go on (`run`); time moves only as the test moves it (`adjust`), waking each wait due on the
//! way in the order it is due, and running what it woke before the next.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};

use futures_lite::future::{BoxedLocal, FutureExt};

use crate::sync::{Clock, Runtime, Spawn};

struct Woken {
    id: u64,
    ready: Arc<Mutex<VecDeque<u64>>>,
}

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.ready
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push_back(self.id);
    }
}

/// A wait on the clock: whether it is due, and who waits on it.
struct Wait {
    due: Cell<bool>,
    waker: RefCell<Option<Waker>>,
}

#[derive(Default)]
struct Inner {
    now: Cell<u64>,
    next: Cell<u64>,
    tasks: RefCell<HashMap<u64, BoxedLocal<()>>>,
    ready: Arc<Mutex<VecDeque<u64>>>,
    /// Each wait by when it is due, then in the order it began.
    waits: RefCell<BTreeMap<(u64, u64), Rc<Wait>>>,
}

/// The executor and clock of a test; clones are the same.
#[derive(Clone, Default)]
pub struct TestRuntime {
    inner: Rc<Inner>,
}

/// What a task the test started gave, once it is done.
pub struct Handle<T> {
    out: Rc<RefCell<Option<T>>>,
}

impl<T> Handle<T> {
    pub fn is_done(&self) -> bool {
        self.out.borrow().is_some()
    }

    /// What it gave; it isn't done.
    pub fn take(&self) -> T {
        self.out.borrow_mut().take().expect("the task isn't done")
    }
}

impl TestRuntime {
    pub fn new() -> TestRuntime {
        TestRuntime::default()
    }

    /// Itself as a driver runs on it.
    pub fn runtime(&self) -> Runtime {
        Runtime {
            clock: Rc::new(self.clone()),
            spawn: Rc::new(self.clone()),
        }
    }

    pub fn now(&self) -> u64 {
        self.inner.now.get()
    }

    /// Starts a task the test waits on, or lets go (Effect's `forkChild`); it runs from the next `run`.
    pub fn start<T: 'static>(&self, future: impl Future<Output = T> + 'static) -> Handle<T> {
        let out = Rc::new(RefCell::new(None));
        let into = out.clone();
        self.spawn(
            async move {
                let value = future.await;
                *into.borrow_mut() = Some(value);
            }
            .boxed_local(),
        );
        Handle { out }
    }

    /// What a future gives as it runs now, before any task it starts runs, as an Effect the test yields to runs until
    /// it would wait: it must not wait.
    pub fn at_once<T>(&self, future: impl Future<Output = T>) -> T {
        let mut future = std::pin::pin!(future);
        match future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("it waits on something, where it was to be done at once"),
        }
    }

    /// Runs a task to its end, with every other it wakes; it must not wait on the clock.
    pub fn finish<T: 'static>(&self, future: impl Future<Output = T> + 'static) -> T {
        let handle = self.start(future);
        self.run();
        assert!(
            handle.is_done(),
            "the task waits on something that never comes"
        );
        handle.take()
    }

    /// Runs every task that can go on, until none can (Effect's `yieldNow`, as many times as it takes).
    pub fn run(&self) {
        loop {
            let next = self
                .inner
                .ready
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .pop_front();
            let Some(id) = next else { return };
            let Some(mut task) = self.inner.tasks.borrow_mut().remove(&id) else {
                continue;
            };
            let waker = Waker::from(Arc::new(Woken {
                id,
                ready: self.inner.ready.clone(),
            }));
            if task
                .as_mut()
                .poll(&mut Context::from_waker(&waker))
                .is_pending()
            {
                self.inner.tasks.borrow_mut().insert(id, task);
            }
        }
    }

    /// Moves the clock on (Effect's `TestClock.adjust`): each wait due on the way wakes in the order it is due, at its
    /// time, and what it woke runs before the next.
    pub fn adjust(&self, ms: u64) {
        self.run();
        let end = self.inner.now.get() + ms;
        loop {
            let first = {
                let mut waits = self.inner.waits.borrow_mut();
                match waits.first_key_value() {
                    Some((&(due, _), _)) if due <= end => waits.pop_first(),
                    _ => None,
                }
            };
            let Some(((due, _), wait)) = first else { break };
            self.inner.now.set(self.inner.now.get().max(due));
            wait.due.set(true);
            if let Some(waker) = wait.waker.borrow_mut().take() {
                waker.wake();
            }
            self.run();
        }
        self.inner.now.set(end);
        self.run();
    }

    /// How many tasks are still to end.
    pub fn tasks(&self) -> usize {
        self.inner.tasks.borrow().len()
    }
}

impl Spawn for TestRuntime {
    fn spawn(&self, task: BoxedLocal<()>) {
        let id = self.inner.next.get() + 1;
        self.inner.next.set(id);
        self.inner.tasks.borrow_mut().insert(id, task);
        self.inner
            .ready
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push_back(id);
    }
}

/// A wait as its task holds it: dropped before it is due, it is waited for no more.
struct Sleep {
    wait: Rc<Wait>,
    key: (u64, u64),
    inner: Rc<Inner>,
}

impl Future for Sleep {
    type Output = ();

    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.wait.due.get() {
            return Poll::Ready(());
        }
        *self.wait.waker.borrow_mut() = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        if !self.wait.due.get()
            && let Ok(mut waits) = self.inner.waits.try_borrow_mut()
        {
            waits.remove(&self.key);
        }
    }
}

impl Clock for TestRuntime {
    fn now(&self) -> u64 {
        self.inner.now.get()
    }

    fn sleep(&self, ms: u64) -> BoxedLocal<()> {
        if ms == 0 {
            return futures_lite::future::ready(()).boxed_local();
        }
        let order = self.inner.next.get() + 1;
        self.inner.next.set(order);
        let key = (self.inner.now.get() + ms, order);
        let wait = Rc::new(Wait {
            due: Cell::new(false),
            waker: RefCell::new(None),
        });
        self.inner.waits.borrow_mut().insert(key, wait.clone());
        Sleep {
            wait,
            key,
            inner: self.inner.clone(),
        }
        .boxed_local()
    }
}
