//! A loop's items that failed, each kept apart for a while (`backoff`, packages/runtime/src/store/instance/failures.ts;
//! ADR-047).

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::clock::SharedClock;

/// How long an item waits after it first failed, in milliseconds.
const FIRST: i64 = 10_000;

/// The longest it waits.
const MOST: i64 = 10 * 60_000;

/// One that failed: how often in a row, and when it may be tried again.
struct Failed {
    times: u32,
    until: i64,
}

/// Which items failed: one is tried again ten seconds after, twice as long after each time it fails again, at most ten
/// minutes, so its loop doesn't pick it again at once and goes on with the rest meanwhile. One that goes through is
/// forgotten, and so is one not tried again long after its wait, which its loop no longer has.
pub struct Tries {
    clock: SharedClock,
    failed: Mutex<HashMap<String, Failed>>,
}

impl Tries {
    pub fn new(clock: SharedClock) -> Self {
        Self {
            clock,
            failed: Mutex::default(),
        }
    }

    fn failed(&self) -> MutexGuard<'_, HashMap<String, Failed>> {
        self.failed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The clock its waits are on.
    pub fn clock(&self) -> &SharedClock {
        &self.clock
    }

    /// When the item may be tried again, in milliseconds since the epoch: 0 for one that hasn't failed.
    pub fn until(&self, item: &str) -> i64 {
        self.failed().get(item).map_or(0, |failed| failed.until)
    }

    /// The item was tried, and went through or didn't.
    pub fn tried(&self, item: &str, went: bool) {
        let now = self.clock.now_millis();
        let mut failed = self.failed();
        failed.retain(|_, failed| now - failed.until <= MOST);
        if went {
            failed.remove(item);
            return;
        }
        let times = failed.get(item).map_or(0, |failed| failed.times) + 1;
        let wait = FIRST.saturating_mul(1 << (times - 1).min(30)).min(MOST);
        let until = now + wait;
        failed.insert(item.to_owned(), Failed { times, until });
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::clock::SteppedClock;

    #[tokio::test]
    async fn one_that_fails_again_waits_twice_as_long_and_one_that_goes_through_is_forgotten() {
        let clock = SteppedClock::new();
        let tries = Tries::new(clock.shared());
        assert_eq!(tries.until("plan"), 0);
        let mut waits = Vec::new();
        for _ in 0..8 {
            tries.tried("plan", false);
            let wait = tries.until("plan") - clock.shared().now_millis();
            waits.push(wait / 1000);
            clock.advance(Duration::from_millis(wait as u64)).await;
        }
        assert_eq!(waits, [10, 20, 40, 80, 160, 320, 600, 600]);
        assert_eq!(tries.until("another"), 0);
        tries.tried("plan", true);
        assert_eq!(tries.until("plan"), 0);
        // One its loop no longer has is forgotten in time.
        tries.tried("gone", false);
        clock.advance(Duration::from_secs(601 + 10)).await;
        tries.tried("another", true);
        assert_eq!(tries.until("gone"), 0);
    }
}
