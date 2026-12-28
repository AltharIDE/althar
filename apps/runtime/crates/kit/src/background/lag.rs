//! How late the runtime's threads ran, for whoever works on Althar (packages/runtime/src/kit/background/lag.ts): the app
//! asks for it (`ALTHAR_LAG_LOG`), packaged or not, and every few seconds the runtime's log says how late its scheduler
//! ran where it ran late at all, so work that holds a thread the window is answered on shows where it happens rather
//! than as a window that crawls. A window's call that took long says so too, by its name (`slow_call`). It stays in the
//! log on this computer, and goes nowhere but with a problem the person reports.

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::registry::{Background, First, Work};
use super::scope::Scope;
use crate::clock::SharedClock;

/// Whether the app asked for the log of a late scheduler: the desktop app does, packaged or not.
pub fn lag_logged(asked: Option<&str>) -> bool {
    asked == Some("1")
}

/// How late the scheduler may run before a window of it is said.
pub const LATE: Duration = Duration::from_millis(100);

/// How long a window's call may take before it is said.
pub const SLOW_CALL: Duration = Duration::from_millis(250);

/// How often the scheduler's delay is measured.
pub const SAMPLE: Duration = Duration::from_millis(100);

/// How late the scheduler ran over the last window: its worst, its 99th percentile and its mean, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Lag {
    pub max_ms: f64,
    pub p99_ms: f64,
    pub mean_ms: f64,
}

/// Nanoseconds as milliseconds to a tenth, as the TypeScript rounds them.
fn ms(ns: f64) -> f64 {
    (ns / 1e5).round() / 10.0
}

/// A window of delays, in nanoseconds, as its worst, p99 and mean: none is no lateness.
pub fn lag_of(max_ns: f64, mean_ns: f64, p99_ns: f64) -> Lag {
    Lag {
        max_ms: ms(max_ns),
        p99_ms: ms(p99_ns),
        mean_ms: if mean_ns.is_nan() { 0.0 } else { ms(mean_ns) },
    }
}

/// The delays measured since the last window was read.
#[derive(Default)]
struct Window {
    delays_ns: Vec<f64>,
}

impl Window {
    /// The window as a `Lag`, and a new one begun.
    fn take(&mut self) -> Lag {
        let mut delays = std::mem::take(&mut self.delays_ns);
        if delays.is_empty() {
            return lag_of(0.0, f64::NAN, 0.0);
        }
        delays.sort_by(f64::total_cmp);
        let max = delays[delays.len() - 1];
        let mean = delays.iter().sum::<f64>() / delays.len() as f64;
        // The nearest rank: the smallest delay at or above 99% of them.
        let rank = ((delays.len() as f64) * 0.99).ceil() as usize;
        let p99 = delays[rank.clamp(1, delays.len()) - 1];
        lag_of(max, mean, p99)
    }
}

/// What reads a window of lateness: the scheduler's own measure unless a test says.
pub type ReadLag = Box<dyn FnMut() -> Lag + Send>;

/// How `watch_lag` watches.
pub struct LagOptions {
    /// How long a window is: five seconds unless said.
    pub every: Duration,
    /// How late is late: `LATE` unless said.
    pub late: Duration,
    /// How a window is read: the scheduler's measure unless a test says.
    pub read: Option<ReadLag>,
}

impl Default for LagOptions {
    fn default() -> Self {
        Self {
            every: Duration::from_secs(5),
            late: LATE,
            read: None,
        }
    }
}

/// Watches the scheduler for as long as `scope` lasts, saying each window of `every` in which it ran later than `late`.
/// Its measure is real time, never the runtime's clock, which a test may hold still: every `SAMPLE` it sleeps and
/// notes how much later than asked it woke.
pub fn watch_lag(background: &Background, scope: &Scope, options: LagOptions) -> Work<()> {
    let late_ms = options.late.as_secs_f64() * 1000.0;
    let mut read: ReadLag = match options.read {
        Some(read) => read,
        None => {
            let window = Arc::new(Mutex::new(Window::default()));
            let sampled = window.clone();
            // Not a round of its own: measuring is no work a test waits for.
            background.run("Lag.sample", scope, move |_| async move {
                loop {
                    let asked = Instant::now();
                    tokio::time::sleep(SAMPLE).await;
                    let delay = asked.elapsed().saturating_sub(SAMPLE);
                    sampled
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .delays_ns
                        .push(delay.as_nanos() as f64);
                }
            });
            Box::new(move || {
                window
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .take()
            })
        }
    };
    background.every(
        "Lag.watch",
        scope,
        options.every,
        First::Interval,
        move || {
            let lag = read();
            async move {
                if lag.max_ms > late_ms {
                    tracing::warn!(
                        max_ms = lag.max_ms,
                        p99_ms = lag.p99_ms,
                        mean_ms = lag.mean_ms,
                        "Event loop ran late"
                    );
                }
            }
        },
    )
}

/// The window's calls that wait by design: `Watch` and `WatchFrom` are its feed of changes, whose reads wait for the
/// next.
const WAITING: [&str; 2] = ["Watch", "WatchFrom"];

/// A window's call that took longer than `SLOW_CALL` on `clock`, said with its name and how long.
pub async fn slow_call<F: Future>(clock: &SharedClock, call: &str, work: F) -> F::Output {
    let began = clock.now_millis();
    let done = work.await;
    let took = clock.now_millis() - began;
    if took > SLOW_CALL.as_millis() as i64 && !WAITING.contains(&call) {
        tracing::warn!(call, ms = took, "Slow call");
    }
    done
}
