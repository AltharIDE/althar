//! A queue a loop takes its work from (Effect's `Queue`, as the runtime's loops use it). What waits in it is the
//! loop's work already, as far as the registry is concerned, so the registry can read how much waits there at any moment
//! (`len`), and a loop's take marks what it took as held in the same step that takes it
//! (`background::Loop::take`).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::Notify;

/// What a take finds once its queue is shut down: nothing more will come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the queue was shut down")]
pub struct Closed;

/// How much a queue keeps.
#[derive(Debug, Clone, Copy)]
enum Keeps {
    /// All that is offered.
    All,
    /// At most this many: what is offered past them pushes out the oldest (Effect's `Queue.sliding`).
    Sliding(usize),
}

struct State<T> {
    items: VecDeque<T>,
    keeps: Keeps,
    closed: bool,
}

struct Inner<T> {
    state: Mutex<State<T>>,
    offered: Notify,
}

/// A queue, shared by whoever offers to it and the loop that takes from it.
pub struct Queue<T> {
    inner: Arc<Inner<T>>,
}

impl<T> Clone for Queue<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> std::fmt::Debug for Queue<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Queue").field("len", &self.len()).finish()
    }
}

/// What a take without waiting found.
pub(crate) enum Taken<T> {
    One(T),
    Empty,
    Closed,
}

impl<T> Queue<T> {
    fn with(keeps: Keeps) -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State {
                    items: VecDeque::new(),
                    keeps,
                    closed: false,
                }),
                offered: Notify::new(),
            }),
        }
    }

    /// A queue that keeps all that is offered to it.
    pub fn unbounded() -> Self {
        Self::with(Keeps::All)
    }

    /// A queue that keeps at most `most`, the newest: one of one is a wake, however many came since it was taken.
    pub fn sliding(most: usize) -> Self {
        Self::with(Keeps::Sliding(most.max(1)))
    }

    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Puts it in without waking whoever waits: `wake` does, once everything said at once is in every queue.
    pub(crate) fn put(&self, one: T) -> bool {
        let mut state = self.lock();
        if state.closed {
            return false;
        }
        if let Keeps::Sliding(most) = state.keeps {
            while state.items.len() >= most {
                state.items.pop_front();
            }
        }
        state.items.push_back(one);
        true
    }

    /// Wakes whatever waits for something offered.
    pub(crate) fn wake(&self) {
        self.inner.offered.notify_waiters();
    }

    /// Offers one; false where the queue is shut down, which keeps nothing more.
    pub fn offer(&self, one: T) -> bool {
        let put = self.put(one);
        self.wake();
        put
    }

    /// Offers each, in order, in one step: whatever takes from it finds them all there.
    pub fn offer_all(&self, all: impl IntoIterator<Item = T>) -> bool {
        let mut put = true;
        for one in all {
            put &= self.put(one);
        }
        self.wake();
        put
    }

    /// How many wait in it now.
    pub fn len(&self) -> usize {
        self.lock().items.len()
    }

    /// Whether nothing waits in it.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Takes all that waits in it now.
    pub fn clear(&self) -> Vec<T> {
        self.lock().items.drain(..).collect()
    }

    /// Shuts it down: what waits in it is dropped, nothing more is kept, and whatever takes from it finds it closed.
    pub fn close(&self) {
        {
            let mut state = self.lock();
            state.closed = true;
            state.items.clear();
        }
        self.wake();
    }

    /// Whether it is shut down.
    pub fn is_closed(&self) -> bool {
        self.lock().closed
    }

    pub(crate) fn try_take(&self) -> Taken<T> {
        let mut state = self.lock();
        match state.items.pop_front() {
            Some(one) => Taken::One(one),
            None if state.closed => Taken::Closed,
            None => Taken::Empty,
        }
    }

    /// Over once something waits in it, or it is shut down; takes nothing.
    pub(crate) async fn ready(&self) {
        loop {
            let offered = self.inner.offered.notified();
            tokio::pin!(offered);
            // Listening before looking: an offer between the two still wakes it.
            offered.as_mut().enable();
            {
                let state = self.lock();
                if !state.items.is_empty() || state.closed {
                    return;
                }
            }
            offered.await;
        }
    }

    /// Takes the next one, waiting until there is one, as `Queue.take` does: past the registry, which can't see what
    /// it took until a round begins. A loop takes through the registry (`Loop::take`).
    pub async fn take(&self) -> Result<T, Closed> {
        loop {
            match self.try_take() {
                Taken::One(one) => return Ok(one),
                Taken::Closed => return Err(Closed),
                Taken::Empty => self.ready().await,
            }
        }
    }
}

/// A queue as the registry sees it: how much waits there, and which queue it is.
pub(crate) trait Waiting: Send + Sync {
    fn waiting(&self) -> usize;
    fn key(&self) -> usize;
}

impl<T: Send> Waiting for Queue<T> {
    fn waiting(&self) -> usize {
        self.len()
    }

    fn key(&self) -> usize {
        Arc::as_ptr(&self.inner) as *const () as usize
    }
}
