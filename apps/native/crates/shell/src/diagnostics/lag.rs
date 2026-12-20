//! How late the app's own thread ran (apps/desktop/src/main/diagnostics/lag.ts; docs/decisions/foundations.md, The UI
//! is instant): every few seconds main.log says how late it ran, where it ran late at all, with the same 100 ms as the
//! runtime's log, so a slowness a person reports has its evidence in the logs they send. The window's loop says how late
//! each of its turns ran (`LagMeter::ran_late`); this keeps the worst, the 99th percentile and the mean of each window
//! of it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::logs::MainLog;

/// How late the loop may run before a window of it is said.
pub const LATE_MS: f64 = 100.0;
/// How long each window of it is.
pub const EVERY: Duration = Duration::from_secs(5);

/// How late the loop ran over the last window: its worst, its p99 and its mean, in milliseconds, to a tenth.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lag {
    pub max_ms: f64,
    pub p99_ms: f64,
    pub mean_ms: f64,
}

fn tenth(ms: f64) -> f64 {
    (ms * 10.0).round() / 10.0
}

/// What a window of delays says.
pub fn lag_of(delays_ms: &[f64]) -> Lag {
    if delays_ms.is_empty() {
        return Lag::default();
    }
    let mut sorted = delays_ms.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = ((sorted.len() as f64) * 0.99).ceil() as usize;
    Lag {
        max_ms: tenth(sorted[sorted.len() - 1]),
        p99_ms: tenth(sorted[at.clamp(1, sorted.len()) - 1]),
        mean_ms: tenth(sorted.iter().sum::<f64>() / sorted.len() as f64),
    }
}

/// The loop's delays, as it says them; cloned, the same.
#[derive(Clone, Default)]
pub struct LagMeter {
    delays: Arc<Mutex<Vec<f64>>>,
}

impl LagMeter {
    /// The loop ran a turn this much later than it was due.
    pub fn ran_late(&self, by: Duration) {
        if let Ok(mut delays) = self.delays.lock() {
            // A window holds no more than a turn every millisecond would.
            if delays.len() < 10_000 {
                delays.push(by.as_secs_f64() * 1_000.0);
            }
        }
    }

    /// The window so far, which starts afresh.
    pub fn take(&self) -> Lag {
        let delays = self
            .delays
            .lock()
            .map(|mut delays| std::mem::take(&mut *delays))
            .unwrap_or_default();
        lag_of(&delays)
    }

    /// Says in main.log each window in which the loop ran later than `LATE_MS`, from a thread of its own.
    pub fn watch(&self, log: MainLog) {
        let meter = self.clone();
        let _ = std::thread::Builder::new()
            .name("althar-lag".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(EVERY);
                    let lag = meter.take();
                    if lag.max_ms > LATE_MS {
                        log.warn(
                            "Event loop ran late",
                            &[
                                ("max_ms", lag.max_ms.into()),
                                ("p99_ms", lag.p99_ms.into()),
                                ("mean_ms", lag.mean_ms.into()),
                            ],
                        );
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_the_worst_the_99th_percentile_and_the_mean_of_a_window() {
        assert_eq!(lag_of(&[]), Lag::default());
        let mut delays = vec![1.0; 99];
        delays.push(250.04);
        assert_eq!(
            lag_of(&delays),
            Lag {
                max_ms: 250.0,
                p99_ms: 1.0,
                mean_ms: 3.5
            }
        );
        let meter = LagMeter::default();
        meter.ran_late(Duration::from_millis(120));
        assert_eq!(meter.take().max_ms, 120.0);
        assert_eq!(meter.take(), Lag::default());
    }
}
