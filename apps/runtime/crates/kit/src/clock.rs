//! The runtime's one clock (packages/runtime reads Effect's `Clock`; docs/plans/native/runtime.md, 1.4): what time it
//! is, and a sleep on that time. The runtime reads time only through it, so a test, and the conformance harness's
//! `advance`, move it by hand (`SteppedClock`) and two runtimes write the same timestamps.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::oneshot;

/// A sleep on a clock: over once the clock has reached its end.
pub type Sleep = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// What time it is, and a sleep on that time.
pub trait Clock: Send + Sync + 'static {
    /// The time now, in milliseconds since the Unix epoch, as JavaScript's `Date.now()` counts them.
    fn now_millis(&self) -> i64;
    /// Over once `duration` has gone by on this clock.
    fn sleep(&self, duration: Duration) -> Sleep;
    /// A sleep of `duration`, with when it ends on this clock, read in the same step as the sleep begins: what waits
    /// for it can tell its end has come without racing a move of the clock.
    fn sleep_ending(&self, duration: Duration) -> (i64, Sleep) {
        (
            self.now_millis().saturating_add(millis_of(duration)),
            self.sleep(duration),
        )
    }
    /// A sleep that ends at `at`, or at once where that has come, with when it ends: how long is left is read in the same step
    /// as the sleep begins, so a move of the clock just before it isn't slept again.
    fn sleep_until(&self, at: i64) -> (i64, Sleep) {
        let left = at.saturating_sub(self.now_millis()).max(0);
        self.sleep_ending(Duration::from_millis(left.unsigned_abs()))
    }
}

/// A duration in whole milliseconds, as the clock counts them.
fn millis_of(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

/// A clock shared by everything that reads it.
pub type SharedClock = Arc<dyn Clock>;

/// The computer's clock, with tokio's timer for its sleeps.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl SystemClock {
    /// The computer's clock, shared.
    pub fn shared() -> SharedClock {
        Arc::new(Self)
    }
}

impl Clock for SystemClock {
    fn now_millis(&self) -> i64 {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(since) => i64::try_from(since.as_millis()).unwrap_or(i64::MAX),
            Err(before) => -i64::try_from(before.duration().as_millis()).unwrap_or(i64::MAX),
        }
    }

    fn sleep(&self, duration: Duration) -> Sleep {
        Box::pin(tokio::time::sleep(duration))
    }
}

/// How many turns of the scheduler `SteppedClock::advance` gives what it woke, before it looks for the next to wake:
/// enough for a woken loop to run its round and sleep again, as Effect's `TestClock.adjust` lets it.
const TURNS: usize = 32;

#[derive(Default)]
struct Stepped {
    now: i64,
    /// Each sleeper, by when it ends and the order it began in.
    sleepers: BTreeMap<(i64, u64), oneshot::Sender<()>>,
    made: u64,
}

/// A clock that stands still until it is moved: Effect's `TestClock`, and the harness's `advance {ms}`. It starts at
/// the epoch unless told otherwise; a sleep of nothing is over at once, as Effect's is.
#[derive(Clone, Default)]
pub struct SteppedClock {
    state: Arc<Mutex<Stepped>>,
}

impl SteppedClock {
    /// A clock at the epoch.
    pub fn new() -> Self {
        Self::default()
    }

    /// A clock at `now`, in milliseconds since the epoch.
    pub fn at(now: i64) -> Self {
        let clock = Self::default();
        clock.lock().now = now;
        clock
    }

    /// This clock, shared as the runtime's.
    pub fn shared(&self) -> SharedClock {
        Arc::new(self.clone())
    }

    fn lock(&self) -> MutexGuard<'_, Stepped> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// How many sleep on it now.
    pub fn sleeping(&self) -> usize {
        self.lock().sleepers.len()
    }

    /// Sets the clock back by `by`, as a person or the network may a computer's: what sleeps ends as long from now as it would
    /// have, as time itself went on.
    pub fn set_back(&self, by: Duration) {
        let by = millis_of(by);
        let mut state = self.lock();
        state.now -= by;
        let sleepers = std::mem::take(&mut state.sleepers).into_iter();
        state.sleepers = sleepers
            .map(|((end, made), tell)| ((end - by, made), tell))
            .collect();
    }

    /// Moves the clock on by `by`, waking each sleep that ends on the way at its own time and in the order the sleeps
    /// began, and giving what it woke turns of the scheduler to run on, so a loop woken sleeps again before the clock
    /// passes its next end, as Effect's `TestClock.adjust` does.
    pub async fn advance(&self, by: Duration) {
        let target = self.lock().now.saturating_add(millis_of(by));
        self.advance_to(target).await;
    }

    /// Moves the clock on to `target`, as `advance` does; a time before now leaves it where it is.
    pub async fn advance_to(&self, target: i64) {
        // What was started just now sleeps first, so its sleep ends after a time it began at, as a forked fiber's does.
        for _ in 0..TURNS {
            tokio::task::yield_now().await;
        }
        loop {
            let due = {
                let mut state = self.lock();
                match state.sleepers.keys().next().copied() {
                    Some(key) if key.0 <= target => {
                        state.now = state.now.max(key.0);
                        state.sleepers.remove(&key)
                    }
                    _ => {
                        state.now = state.now.max(target);
                        None
                    }
                }
            };
            let Some(woken) = due else { break };
            // One woken that nothing waits on any more was dropped: nothing to run.
            let _ = woken.send(());
            for _ in 0..TURNS {
                tokio::task::yield_now().await;
            }
        }
        for _ in 0..TURNS {
            tokio::task::yield_now().await;
        }
    }
}

impl Stepped {
    fn sleep_to(&mut self, end: i64) -> (i64, Sleep) {
        if end <= self.now {
            return (self.now, Box::pin(std::future::ready(())));
        }
        let (tell, told) = oneshot::channel();
        self.made += 1;
        let key = (end, self.made);
        self.sleepers.insert(key, tell);
        // A sleep dropped before its end leaves its sender behind: the clock drops it as it passes, with nothing woken.
        (
            end,
            Box::pin(async move {
                let _ = told.await;
            }),
        )
    }
}

impl Clock for SteppedClock {
    fn now_millis(&self) -> i64 {
        self.lock().now
    }

    fn sleep(&self, duration: Duration) -> Sleep {
        self.sleep_ending(duration).1
    }

    fn sleep_ending(&self, duration: Duration) -> (i64, Sleep) {
        let mut state = self.lock();
        let end = state.now.saturating_add(millis_of(duration));
        state.sleep_to(end)
    }

    fn sleep_until(&self, at: i64) -> (i64, Sleep) {
        self.lock().sleep_to(at)
    }
}

/// An instant in UTC as ISO 8601 with milliseconds, `2026-09-28T20:34:23.123Z`, as JavaScript's `toISOString` writes it
/// (years 0 to 9999; the store's timestamps are never outside them).
pub fn iso_of_millis(millis: i64) -> String {
    let days = millis.div_euclid(86_400_000);
    let in_day = millis.rem_euclid(86_400_000);
    let (year, month, day) = civil_of_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        in_day / 3_600_000,
        in_day / 60_000 % 60,
        in_day / 1000 % 60,
        in_day % 1000
    )
}

/// The date of a day counted from the epoch (Howard Hinnant's `civil_from_days`).
fn civil_of_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn writes_an_instant_as_javascript_does() {
        assert_eq!(iso_of_millis(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_of_millis(90_061_001), "1970-01-02T01:01:01.001Z");
        assert_eq!(iso_of_millis(1_790_627_663_123), "2026-09-28T20:34:23.123Z");
        assert_eq!(iso_of_millis(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(iso_of_millis(-1), "1969-12-31T23:59:59.999Z");
    }

    #[test]
    fn reads_the_computers_time() {
        let now = SystemClock.now_millis();
        // After this was written, and before the year 3000.
        assert!(now > 1_790_000_000_000 && now < 32_503_680_000_000);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn stands_still_until_moved_and_wakes_each_sleep_at_its_time() {
        let clock = SteppedClock::new();
        let woke = Arc::new(Mutex::new(Vec::new()));
        let mut sleeps = Vec::new();
        for (name, ms) in [("late", 300_u64), ("early", 100), ("same", 100)] {
            let sleep = clock.sleep(Duration::from_millis(ms));
            let woke = woke.clone();
            let clock = clock.clone();
            sleeps.push(spawn(async move {
                sleep.await;
                woke.lock().unwrap().push((name, clock.now_millis()));
            }));
        }
        tokio::task::yield_now().await;
        assert_eq!(clock.now_millis(), 0);
        assert_eq!(clock.sleeping(), 3);
        clock.advance(Duration::from_millis(99)).await;
        assert!(woke.lock().unwrap().is_empty());
        clock.advance(Duration::from_millis(1)).await;
        assert_eq!(*woke.lock().unwrap(), [("early", 100), ("same", 100)]);
        clock.advance(Duration::from_millis(1000)).await;
        assert_eq!(
            *woke.lock().unwrap(),
            [("early", 100), ("same", 100), ("late", 300)]
        );
        assert_eq!(clock.now_millis(), 1100);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_sleep_until_a_time_sleeps_no_move_of_the_clock_again() {
        let clock = SteppedClock::new();
        let at = clock.now_millis() + 100;
        clock.advance(Duration::from_millis(60)).await;
        let (end, sleep) = clock.sleep_until(at);
        assert_eq!(end, 100);
        clock.advance(Duration::from_millis(40)).await;
        sleep.await;
        let (end, sleep) = clock.sleep_until(at);
        assert_eq!((end, clock.sleeping()), (100, 0));
        sleep.await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn lets_a_woken_loop_sleep_again_before_passing_its_next_end() {
        let clock = SteppedClock::new();
        let rounds = Arc::new(AtomicUsize::new(0));
        let looping = {
            let clock = clock.clone();
            let rounds = rounds.clone();
            async move {
                loop {
                    clock.sleep(Duration::from_secs(60)).await;
                    rounds.fetch_add(1, Ordering::SeqCst);
                }
            }
        };
        let _loop = spawn(looping);
        tokio::task::yield_now().await;
        clock.advance(Duration::from_secs(5 * 60)).await;
        assert_eq!(rounds.load(Ordering::SeqCst), 5);
        assert_eq!(clock.sleeping(), 1);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn ends_a_sleep_of_nothing_at_once() {
        SteppedClock::new().sleep(Duration::ZERO).await;
    }

    /// Spawned for these tests alone: the clock sits below the registry, which spawns everything else.
    #[allow(clippy::disallowed_methods)]
    fn spawn<F: Future<Output = ()> + Send + 'static>(future: F) -> tokio::task::JoinHandle<()> {
        tokio::spawn(future)
    }
}
