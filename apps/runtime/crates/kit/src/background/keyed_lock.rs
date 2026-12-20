//! One at a time per key: a task's, a thread's, a place's (packages/runtime/src/kit/background/keyedLock.ts). A key's
//! lock is kept only while something holds it or waits on it, so keys come and go for as long as Althar runs without
//! one staying behind for each.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};

struct Held {
    lock: Arc<tokio::sync::Mutex<()>>,
    /// Those holding it or waiting on it.
    users: usize,
}

/// Locks by key.
#[derive(Default)]
pub struct KeyedLock {
    held: Mutex<HashMap<String, Held>>,
}

/// One user of a key's lock: let go of however its work ends, interrupted included.
struct User<'a> {
    locks: &'a KeyedLock,
    key: &'a str,
    lock: Arc<tokio::sync::Mutex<()>>,
}

impl Drop for User<'_> {
    fn drop(&mut self) {
        let mut map = self.locks.map();
        if let Some(held) = map.get_mut(self.key)
            && Arc::ptr_eq(&held.lock, &self.lock)
        {
            held.users -= 1;
            if held.users == 0 {
                map.remove(self.key);
            }
        }
    }
}

impl KeyedLock {
    /// No key held.
    pub fn new() -> Self {
        Self::default()
    }

    fn map(&self) -> MutexGuard<'_, HashMap<String, Held>> {
        self.held
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Runs `work` once no other on `key` is running, then lets the next go.
    pub async fn with_lock<F: Future>(&self, key: &str, work: F) -> F::Output {
        let lock = {
            let mut map = self.map();
            let held = map.entry(key.to_owned()).or_insert_with(|| Held {
                lock: Arc::default(),
                users: 0,
            });
            held.users += 1;
            held.lock.clone()
        };
        let user = User {
            locks: self,
            key,
            lock,
        };
        let done = {
            let _turn = user.lock.lock().await;
            work.await
        };
        drop(user);
        done
    }

    /// How many keys are held or waited on: the locks kept now.
    pub fn size(&self) -> usize {
        self.map().len()
    }
}
