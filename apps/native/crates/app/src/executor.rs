//! What the store's driver runs on, from GPUI (althar-store's `Runtime`): its clock, GPUI's, whose timers a test steps;
//! and its tasks, on the window's thread, each to its end.

use std::rc::Rc;
use std::time::{Duration, Instant};

use althar_store::sync::{Clock, Runtime, Spawn};
use futures_lite::future::{BoxedLocal, FutureExt};
use gpui_kit::{BackgroundExecutor, ForegroundExecutor};

struct GpuiClock {
    executor: BackgroundExecutor,
    since: Instant,
}

impl Clock for GpuiClock {
    fn now(&self) -> u64 {
        self.executor
            .now()
            .saturating_duration_since(self.since)
            .as_millis() as u64
    }

    fn sleep(&self, ms: u64) -> BoxedLocal<()> {
        if ms == 0 {
            return async {}.boxed_local();
        }
        self.executor.timer(Duration::from_millis(ms)).boxed_local()
    }
}

struct GpuiSpawn {
    executor: ForegroundExecutor,
}

impl Spawn for GpuiSpawn {
    fn spawn(&self, task: BoxedLocal<()>) {
        self.executor.spawn(task).detach();
    }
}

/// The store's runtime on GPUI's executors.
pub fn runtime(background: BackgroundExecutor, foreground: ForegroundExecutor) -> Runtime {
    let since = background.now();
    Runtime {
        clock: Rc::new(GpuiClock {
            executor: background,
            since,
        }),
        spawn: Rc::new(GpuiSpawn {
            executor: foreground,
        }),
    }
}
