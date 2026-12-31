//! What a runtime under test control stands on in place of the computer's clock and randomness: a clock that stands
//! still until it is moved, and ids random only by a seed, byte for byte the TypeScript's (`stand.ts`), so two runtimes
//! started and driven the same write the same times and ids.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use althar_domain::{Random, RandomUnavailable};
use althar_kit::clock::{Clock, Sleep, SystemClock};
use althar_kit::machine::size::Size;
use althar_rt_place::connections::connectivity::Connectivity;
use ring::digest::{SHA256, digest};
use serde::Deserialize;
use tokio::sync::oneshot;

use crate::ground::Ground;

/// The longest sleep that takes the computer's own time (`SHORT_SLEEP`).
pub const SHORT_SLEEP: Duration = Duration::from_millis(2000);

/// Why a runtime can't be started under test control.
#[derive(Debug, thiserror::Error)]
pub enum StandError {
    /// What it was started with isn't a `TestStart`.
    #[error("The test control doesn't read: {0}")]
    Unreadable(#[from] serde_json::Error),
    /// The time isn't one.
    #[error("The clock can't stand at {0}")]
    Clock(String),
}

#[derive(Deserialize)]
struct Start {
    clock: String,
    ids: String,
}

/// Bytes random only by a seed: SHA-256 of the seed, a colon and the block's number, a block after another from 0.
struct SeededBytes {
    seed: String,
    block: u64,
    left: Vec<u8>,
}

impl SeededBytes {
    fn new(seed: &str) -> Self {
        Self {
            seed: seed.to_owned(),
            block: 0,
            left: Vec::new(),
        }
    }

    fn fill(&mut self, bytes: &mut [u8]) {
        while self.left.len() < bytes.len() {
            let block = format!("{}:{}", self.seed, self.block);
            self.left
                .extend_from_slice(digest(&SHA256, block.as_bytes()).as_ref());
            self.block += 1;
        }
        let size = bytes.len();
        for (byte, taken) in bytes.iter_mut().zip(self.left.drain(..size)) {
            *byte = taken;
        }
    }
}

/// The ids' randomness, given a new seed by the harness.
#[derive(Clone)]
struct Seeded(Arc<Mutex<SeededBytes>>);

impl Seeded {
    fn lock(&self) -> MutexGuard<'_, SeededBytes> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Random for Seeded {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        self.lock().fill(bytes);
        Ok(())
    }
}

struct Standing {
    now: i64,
    made: u64,
    /// Each long sleep, by when it ends and the order it began in.
    sleepers: BTreeMap<(i64, u64), oneshot::Sender<()>>,
}

/// A clock that stands until it is advanced, but for its short sleeps, which take the computer's own time.
#[derive(Clone)]
struct StandingClock(Arc<Mutex<Standing>>);

impl StandingClock {
    fn lock(&self) -> MutexGuard<'_, Standing> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Clock for StandingClock {
    fn now_millis(&self) -> i64 {
        self.lock().now
    }

    fn sleep(&self, duration: Duration) -> Sleep {
        self.sleep_ending(duration).1
    }

    fn sleep_ending(&self, duration: Duration) -> (i64, Sleep) {
        let by = i64::try_from(duration.as_millis()).unwrap_or(i64::MAX);
        let mut standing = self.lock();
        let end = standing.now.saturating_add(by);
        if duration <= SHORT_SLEEP {
            return (end, SystemClock.sleep(duration));
        }
        let (tell, told) = oneshot::channel();
        standing.made += 1;
        let key = (end, standing.made);
        standing.sleepers.insert(key, tell);
        (
            end,
            Box::pin(async move {
                let _ = told.await;
            }),
        )
    }
}

/// What names the machine a test runs on, as `cores,GB`.
pub const MACHINE: &str = "ALTHAR_MACHINE";

/// The machine a test names, else a large one, never the one running it (`machineIn`, apps/desktop/src/runtime/runtime.ts).
pub fn machine_in(named: Option<&str>) -> Size {
    let (cores, gigabytes) = named
        .and_then(|named| named.split_once(','))
        .and_then(|(cores, gigabytes)| Some((cores.parse().ok()?, gigabytes.parse().ok()?)))
        .filter(|(cores, gigabytes)| *cores > 0 && (1..1 << 20).contains(gigabytes))
        .unwrap_or((64, 256));
    Size {
        cores,
        memory: gigabytes << 30,
    }
}

/// What moves the ground a runtime under test control stands on.
pub struct Stand {
    clock: StandingClock,
    random: Seeded,
}

impl Stand {
    /// The ground `start` says, and what moves it.
    pub fn of(start: &str) -> Result<Ground, StandError> {
        let Start { clock, ids } = serde_json::from_str(start)?;
        let at: jiff::Timestamp = (clock.parse()).map_err(|_| StandError::Clock(clock))?;
        let stand = Self {
            clock: StandingClock(Arc::new(Mutex::new(Standing {
                now: at.as_millisecond(),
                made: 0,
                sleepers: BTreeMap::new(),
            }))),
            random: Seeded(Arc::new(Mutex::new(SeededBytes::new(&ids)))),
        };
        Ok(Ground {
            clock: Arc::new(stand.clock.clone()),
            random: Box::new(stand.random.clone()),
            machine: machine_in(None),
            pressure: None,
            connectivity: Connectivity::default(),
            accounts: Default::default(),
            stand: Some(stand),
        })
    }

    /// Moves the clock on in one step, as a computer's that slept and woke, then ends each sleep it passed, in the order
    /// they end. It waits for nothing they start.
    pub fn advance(&self, by: i64) {
        let over = {
            let mut standing = self.clock.lock();
            standing.now = standing.now.saturating_add(by);
            let after = (standing.now.saturating_add(1), 0);
            let going_on = standing.sleepers.split_off(&after);
            std::mem::replace(&mut standing.sleepers, going_on)
        };
        for wake in over.into_values() {
            let _ = wake.send(());
        }
    }

    /// The ids made from here on are random by `seed`, from its first byte.
    pub fn seed(&self, seed: &str) {
        *self.random.lock() = SeededBytes::new(seed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stand() -> (Stand, Ground) {
        let mut ground =
            Stand::of(r#"{"clock":"2026-12-01T09:00:00.000Z","ids":"a seed"}"#).unwrap();
        (ground.stand.take().unwrap(), ground)
    }

    #[test]
    fn makes_the_typescripts_bytes_by_a_seed() {
        // `seededBytes('a seed')`, 16, 40 and 8 at a time, in packages/runtime/src/api/testing/stand.ts.
        let (stand, mut ground) = stand();
        let mut taken = |size: usize| {
            let mut bytes = vec![0; size];
            ground.random.fill(&mut bytes).unwrap();
            bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(taken(16), FIRST);
        assert_eq!(taken(40), THEN);
        assert_eq!(taken(8), LAST);
        stand.seed("a seed");
        assert_eq!(taken(16), FIRST);
    }

    const FIRST: &str = "c8ecb95686c43e2d4a4e6eb088f14ce0";
    const THEN: &str =
        "8590cc19298929279ede2622007b2a0449b7f9adca7a8dcc88b574f3d501f3fa0e4a1ecf89968eb0";
    const LAST: &str = "4d46ba1718a1b2a8";

    #[tokio::test]
    async fn leaps_in_one_step_and_ends_the_sleeps_it_passed() {
        let (stand, ground) = stand();
        let clock = ground.clock;
        assert_eq!(clock.now_millis(), 1_796_115_600_000);
        let (end, passed) = clock.sleep_ending(Duration::from_secs(60));
        assert_eq!(end, 1_796_115_660_000);
        let mut later = clock.sleep(Duration::from_secs(600));
        stand.advance(120_000);
        passed.await;
        assert_eq!(clock.now_millis(), 1_796_115_720_000);
        let still = tokio::time::timeout(Duration::from_millis(5), &mut later).await;
        assert!(still.is_err());
        // A short one takes the computer's own time, with the clock standing.
        clock.sleep(Duration::from_millis(2)).await;
        assert_eq!(clock.now_millis(), 1_796_115_720_000);
    }

    #[test]
    fn refuses_what_is_no_start() {
        let said = |start| Stand::of(start).err().unwrap().to_string();
        assert!(said("{}").starts_with("The test control doesn't read"));
        assert_eq!(
            said(r#"{"clock":"noon","ids":""}"#),
            "The clock can't stand at noon"
        );
    }
}
