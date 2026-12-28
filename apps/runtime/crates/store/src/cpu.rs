//! Work that takes the processor rather than waits, as reading a long thread's JSON: off the threads that answer, a few
//! at a time (docs/plans/native/runtime.md, 1.3). What the person waits on has places of its own, so a background read
//! never holds one up.

use std::sync::Arc;

use tokio::sync::Semaphore;

use crate::reads::Lane;

/// How much of each lane's work runs at once.
const INTERACTIVE: usize = 2;
const BACKGROUND: usize = 1;

/// The places such work runs in. One a runtime, shared by cloning it.
#[derive(Clone)]
pub struct Cpu {
    interactive: Arc<Semaphore>,
    background: Arc<Semaphore>,
}

impl Default for Cpu {
    fn default() -> Self {
        Self {
            interactive: Arc::new(Semaphore::new(INTERACTIVE)),
            background: Arc::new(Semaphore::new(BACKGROUND)),
        }
    }
}

impl Cpu {
    /// Runs `work` in a place of `lane`'s, in the order asked. A panic in it is raised again here.
    pub async fn run<T: Send + 'static>(
        &self,
        lane: Lane,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let places = match lane {
            Lane::Interactive => &self.interactive,
            Lane::Background => &self.background,
        };
        // Never closed, so it always gives a place; were it ever, the work runs all the same.
        let place = places.clone().acquire_owned().await.ok();
        let done = tokio::task::spawn_blocking(move || {
            let _place = place;
            work()
        })
        .await;
        match done {
            Ok(done) => done,
            Err(failed) => match failed.try_into_panic() {
                Ok(panic) => std::panic::resume_unwind(panic),
                // The tokio runtime is shutting down: nobody waits for this any more.
                Err(_) => std::future::pending().await,
            },
        }
    }
}
