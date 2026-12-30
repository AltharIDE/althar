//! A wait for a time by the wall clock (packages/runtime/src/kit/time/wallWait.ts). A timer stands still while the computer
//! sleeps, on a Mac and on Linux, so one set for a time an hour off is late by as long as the computer slept meanwhile. This
//! one looks at the clock every few seconds, and says whether the computer slept.

use std::time::Duration;

use super::queue::{Closed, Queue};
use super::registry::Loop;

/// How long one sleep is at most, in milliseconds: so soon after the computer wakes, it looks at the clock.
const LOOKS_EVERY: i64 = 5_000;

/// This much past when a sleep was to end, in milliseconds, the computer slept meanwhile.
pub const SLEPT_THROUGH: i64 = 10_000;

/// What a wait for a time came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waited<T> {
    /// What the queue had before the time came.
    pub taken: Option<T>,
    /// Since when nothing looked at the clock, where the computer slept.
    pub slept: Option<i64>,
}

impl Loop {
    /// Takes as `take` does, or is over with nothing once the clock says `at`, once it finds the computer slept, or at a tick.
    pub async fn take_until<T: Send + 'static>(
        &self,
        queue: &Queue<T>,
        at: i64,
    ) -> Result<Waited<T>, Closed> {
        loop {
            let from = self.clock().now_millis();
            let end = at.min(from.saturating_add(LOOKS_EVERY)).max(from);
            let within = Duration::from_millis(end.abs_diff(from));
            let taken = self.take_within(queue, within).await?;
            let now = self.clock().now_millis();
            let slept = (now - end > SLEPT_THROUGH).then_some(from);
            // Over before its end with nothing taken, it was ticked.
            if taken.is_some() || slept.is_some() || now >= at || now < end {
                return Ok(Waited { taken, slept });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::background::{Background, Scope};
    use crate::clock::{Clock, Sleep};

    /// Lets what was woken run on until it waits again.
    async fn settles() {
        for _ in 0..16 {
            tokio::task::yield_now().await;
        }
    }

    /// A computer's clock, whose timers go off only as a test lets the next one.
    #[derive(Default)]
    struct Computer {
        now: AtomicI64,
        timers: tokio::sync::Notify,
    }

    impl Computer {
        /// The next timer goes off, with the clock so much further on.
        async fn goes_on(&self, by: i64) {
            settles().await;
            self.now.fetch_add(by, Ordering::SeqCst);
            self.timers.notify_waiters();
            settles().await;
        }
    }

    impl Clock for Arc<Computer> {
        fn now_millis(&self) -> i64 {
            self.now.load(Ordering::SeqCst)
        }

        fn sleep(&self, _: Duration) -> Sleep {
            let computer = self.clone();
            Box::pin(async move { computer.timers.notified().await })
        }
    }

    type Said = Arc<Mutex<Option<Waited<u8>>>>;

    fn waiting(computer: &Arc<Computer>, queue: &Queue<u8>, at: i64) -> (Scope, Said) {
        let background = Background::new(Arc::new(computer.clone()));
        let (scope, said) = (Scope::new(), Said::default());
        let (queue, tells) = (queue.clone(), said.clone());
        background.run("Waits", &scope, move |looping| async move {
            let waited = looping.take_until(&queue, at).await;
            *tells.lock().unwrap() = waited.ok();
        });
        (scope, said)
    }

    #[tokio::test]
    async fn looks_every_few_seconds_and_is_over_as_the_time_comes() {
        let (computer, queue) = (Arc::new(Computer::default()), Queue::sliding(1));
        let (_scope, said) = waiting(&computer, &queue, 12_000);
        computer.goes_on(5_000).await;
        computer.goes_on(5_010).await;
        assert_eq!(*said.lock().unwrap(), None);
        computer.goes_on(1_990).await;
        let come = Waited {
            taken: None,
            slept: None,
        };
        assert_eq!(*said.lock().unwrap(), Some(come));
    }

    #[tokio::test]
    async fn is_over_soon_after_the_computer_wakes_and_says_since_when_it_slept() {
        let (computer, queue) = (Arc::new(Computer::default()), Queue::sliding(1));
        let (_scope, said) = waiting(&computer, &queue, 7_200_000);
        computer.goes_on(5_000).await;
        computer.goes_on(3_600_000).await;
        let slept = Some(5_000);
        assert_eq!(*said.lock().unwrap(), Some(Waited { taken: None, slept }));
    }

    #[tokio::test]
    async fn says_it_though_something_came_first() {
        let (computer, queue) = (Arc::new(Computer::default()), Queue::sliding(1));
        let (_scope, said) = waiting(&computer, &queue, 7_200_000);
        settles().await;
        computer.now.store(3_600_000, Ordering::SeqCst);
        queue.offer(1);
        settles().await;
        let (taken, slept) = (Some(1), Some(0));
        assert_eq!(*said.lock().unwrap(), Some(Waited { taken, slept }));
    }
}
