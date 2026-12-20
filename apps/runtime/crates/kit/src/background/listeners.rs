//! What a loop hears, said to each listener in a queue of its own (packages/runtime/src/kit/background/listeners.ts).
//! A broadcast hands what it publishes straight to a taker waiting on it, where the registry can't see it until that
//! taker runs again: a test that settles meanwhile finds the loop idle with work about to start. Offered to a queue in
//! the step that says it, what is heard waits there, where the registry sees it, until the loop takes it through the
//! registry (`Loop::stream`).

use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard};

use super::queue::{Queue, Waiting};

/// Those listening to what is said, each with a queue of its own.
pub struct Listeners<T> {
    listening: Arc<Mutex<Vec<Queue<T>>>>,
}

impl<T> Clone for Listeners<T> {
    fn clone(&self) -> Self {
        Self {
            listening: self.listening.clone(),
        }
    }
}

impl<T> Default for Listeners<T> {
    fn default() -> Self {
        Self {
            listening: Arc::default(),
        }
    }
}

fn lock<T>(listening: &Mutex<Vec<Queue<T>>>) -> MutexGuard<'_, Vec<Queue<T>>> {
    listening
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl<T: Clone + Send + 'static> Listeners<T> {
    /// None listening yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Says it to each listening now: put in every queue at once, before any of their takers is woken, as a taker woken
    /// may run there and then. One listening only from then on isn't told it, as with a broadcast.
    pub fn tell(&self, said: T) {
        let now: Vec<Queue<T>> = lock(&self.listening).clone();
        for one in &now {
            one.put(said.clone());
        }
        for one in &now {
            one.wake();
        }
    }

    /// A queue of the listener's own, offered all that is said from now until it is dropped, when it is shut down.
    pub fn listen(&self) -> Listening<T> {
        let queue = Queue::unbounded();
        lock(&self.listening).push(queue.clone());
        Listening {
            queue,
            listening: self.listening.clone(),
        }
    }

    /// How many listen now.
    pub fn count(&self) -> usize {
        lock(&self.listening).len()
    }
}

/// A listener's queue: dropped, it hears nothing more, and whatever takes from it finds it shut down.
pub struct Listening<T: Send + 'static> {
    queue: Queue<T>,
    listening: Arc<Mutex<Vec<Queue<T>>>>,
}

impl<T: Send + 'static> Deref for Listening<T> {
    type Target = Queue<T>;

    fn deref(&self) -> &Queue<T> {
        &self.queue
    }
}

impl<T: Send + 'static> Drop for Listening<T> {
    fn drop(&mut self) {
        let key = Waiting::key(&self.queue);
        lock(&self.listening).retain(|one| Waiting::key(one) != key);
        self.queue.close();
    }
}
