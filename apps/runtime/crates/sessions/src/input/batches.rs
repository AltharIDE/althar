//! Messages sent in a burst are taken together (packages/runtime/src/sessions/input/inputBatches.ts): each is prepared in
//! the order it arrived, and none is delivered until the whole burst is accepted.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use althar_kit::background::{Background, KeyedLock, Latch, Loop, Scope};
use tokio::sync::Notify;

/// A burst ends after this much quiet, once every message's attachments have been prepared.
pub const INPUT_QUIET: Duration = Duration::from_millis(100);

/// What is done for a thread once its burst is over, before what waits on it goes on.
type Flushed = Box<dyn Fn(String) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// What is under way in a burst.
#[derive(Default)]
struct Preparations {
    /// How many messages are being prepared, or agents started to be told one.
    pending: usize,
    /// When the last was.
    last: i64,
    /// Whether any was a message: a burst in which nothing was said has no quiet to wait for, and nothing to do as it ends.
    said: bool,
}

/// One thread's burst.
#[derive(Default)]
struct Batch {
    state: Mutex<Preparations>,
    /// Told as nothing is being prepared any more.
    idle: Notify,
    ready: Latch,
}

impl Batch {
    fn state(&self) -> MutexGuard<'_, Preparations> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// How long of its quiet is left at `now`; none while something is being prepared.
    fn left(&self, now: i64) -> Option<i64> {
        let state = self.state();
        (state.pending == 0).then(|| match state.said {
            true => state.last + INPUT_QUIET.as_millis() as i64 - now,
            false => 0,
        })
    }
}

struct Shared {
    background: Background,
    scope: Scope,
    flushed: Flushed,
    locks: KeyedLock,
    batches: Mutex<HashMap<String, Arc<Batch>>>,
}

impl Shared {
    fn batches(&self) -> MutexGuard<'_, HashMap<String, Arc<Batch>>> {
        self.batches
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn now(&self) -> i64 {
        self.background.clock().now_millis()
    }
}

/// The bursts under way, by thread.
#[derive(Clone)]
pub struct InputBatches(Arc<Shared>);

/// A message being prepared, counted until it is done or given up.
struct Preparing<'a> {
    shared: &'a Shared,
    batch: Arc<Batch>,
}

impl Drop for Preparing<'_> {
    fn drop(&mut self) {
        let now = self.shared.now();
        let mut state = self.batch.state();
        state.pending = state.pending.saturating_sub(1);
        state.last = now;
        if state.pending == 0 {
            self.batch.idle.notify_one();
        }
    }
}

impl InputBatches {
    pub fn new<F, Fut>(background: Background, scope: Scope, flushed: F) -> Self
    where
        F: Fn(String) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        Self(Arc::new(Shared {
            background,
            scope,
            flushed: Box::new(move |thread_id| Box::pin(flushed(thread_id))),
            locks: KeyedLock::new(),
            batches: Mutex::default(),
        }))
    }

    fn preparing(&self, thread_id: &str, says: bool) -> Preparing<'_> {
        let shared = &*self.0;
        let mut batches = shared.batches();
        if let Some(batch) = batches.get(thread_id) {
            let mut state = batch.state();
            state.pending += 1;
            state.said |= says;
            drop(state);
            return Preparing {
                shared,
                batch: Arc::clone(batch),
            };
        }
        let batch = Arc::new(Batch::default());
        *batch.state() = Preparations {
            pending: 1,
            last: shared.now(),
            said: says,
        };
        batches.insert(thread_id.to_owned(), Arc::clone(&batch));
        drop(batches);
        let (of, thread, ours) = (
            Arc::clone(&self.0),
            thread_id.to_owned(),
            Arc::clone(&batch),
        );
        let over = move |looping| async move { over(looping, of, thread, ours).await };
        let name = "InputBatches.over";
        shared.background.run(name, &shared.scope, over);
        Preparing { shared, batch }
    }

    /// Holds the thread's burst open while a message is prepared.
    pub async fn hold<F: Future>(&self, thread_id: &str, preparing: F) -> F::Output {
        let _held = self.preparing(thread_id, true);
        preparing.await
    }

    /// Holds it open while an agent is started to be told something, which holds it again: where it never is, the burst ends as
    /// the start does, and does nothing.
    pub async fn starting<F: Future>(&self, thread_id: &str, starting: F) -> F::Output {
        let _held = self.preparing(thread_id, false);
        starting.await
    }

    /// The same, one message at a time, in the order they arrived.
    pub async fn accepting<F: Future>(&self, thread_id: &str, accepting: F) -> F::Output {
        let _held = self.preparing(thread_id, true);
        self.0.locks.with_lock(thread_id, accepting).await
    }

    /// Whether the thread has a burst under way.
    pub fn pending(&self, thread_id: &str) -> bool {
        self.0.batches().contains_key(thread_id)
    }

    /// Over once the thread has no burst under way.
    pub async fn ready(&self, thread_id: &str) {
        loop {
            let batch = self.0.batches().get(thread_id).cloned();
            match batch {
                None => return,
                Some(batch) => batch.ready.wait().await,
            }
        }
    }
}

/// Waits out a burst: quiet since its last message, and quiet still once what is done as it ends was.
async fn over(looping: Loop, shared: Arc<Shared>, thread_id: String, batch: Arc<Batch>) {
    loop {
        match batch.left(shared.now()) {
            None => batch.idle.notified().await,
            Some(left) if left > 0 => {
                looping
                    .sleep(Duration::from_millis(left.unsigned_abs()))
                    .await;
            }
            Some(_) => {
                let ending = async {
                    if batch.state().said {
                        (shared.flushed)(thread_id.clone()).await;
                    }
                    // Another message can arrive while the interruption is being acknowledged.
                    let mut batches = shared.batches();
                    let over = batch.left(shared.now()).is_some_and(|left| left <= 0);
                    if over {
                        batches.remove(&thread_id);
                    }
                    over.then_some(())
                };
                if looping.round(ending).await.is_some() {
                    break;
                }
            }
        }
    }
    batch.ready.open();
}
