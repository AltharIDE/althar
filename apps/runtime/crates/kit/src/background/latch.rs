//! A latch: once opened it stays open, and whatever waits on it, or waits later, goes on. Effect's `Deferred<void>`,
//! as the registry uses it: made again where it must close.

use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::Notify;

#[derive(Default)]
pub(crate) struct Latch {
    open: AtomicBool,
    told: Notify,
}

impl Latch {
    /// Opens it: what waits on it goes on, and so does whatever waits on it from now on.
    pub(crate) fn open(&self) {
        self.open.store(true, Ordering::SeqCst);
        self.told.notify_waiters();
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    /// Over once it is open.
    pub(crate) async fn wait(&self) {
        loop {
            let told = self.told.notified();
            tokio::pin!(told);
            // Listening before looking: an `open` between the two still wakes it.
            told.as_mut().enable();
            if self.is_open() {
                return;
            }
            told.await;
        }
    }
}
