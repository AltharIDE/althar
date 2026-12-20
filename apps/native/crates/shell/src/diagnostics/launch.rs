//! This launch as main.log tells it (apps/desktop/src/main/diagnostics/launch.ts): when the process started and each
//! step the window and the runtime reach, from that start; and its first screen, drawn or not to come, which work in the
//! background waits for: the runtime's, the updater's, and the first look for updates.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use super::logs::{Field, MainLog};

/// This launch; cloned, the same.
#[derive(Clone)]
pub struct Launch {
    log: MainLog,
    started: Instant,
    drawn: Arc<(Mutex<bool>, Condvar)>,
    tell_runtime: Arc<dyn Fn() + Send + Sync>,
}

impl Launch {
    /// Starts the launch's log, `started` when the process did; `tell_runtime` says to the runtime that the first
    /// screen is up.
    pub fn start(
        log: MainLog,
        started: Instant,
        tell_runtime: impl Fn() + Send + Sync + 'static,
    ) -> Launch {
        log.info(
            "Startup",
            &[
                ("stage", "process-start".into()),
                ("elapsed_ms", 0u64.into()),
                ("pid", std::process::id().into()),
            ],
        );
        let launch = Launch {
            log,
            started,
            drawn: Arc::default(),
            tell_runtime: Arc::new(tell_runtime),
        };
        launch.mark("main-entry", None, None);
        launch
    }

    /// Puts a step of the start in the log, with how long it took where that's known, and the window it was in.
    pub fn mark(&self, stage: &str, duration_ms: Option<f64>, window_id: Option<u64>) {
        let mut fields: Vec<(&str, Field)> = vec![
            ("stage", stage.into()),
            (
                "elapsed_ms",
                (self.started.elapsed().as_millis() as u64).into(),
            ),
        ];
        if let Some(duration) = duration_ms.filter(|duration| duration.is_finite()) {
            fields.push(("duration_ms", duration.into()));
        }
        fields.push(("pid", std::process::id().into()));
        if let Some(window) = window_id {
            fields.push(("window_id", window.into()));
        }
        self.log.info("Startup", &fields);
    }

    /// A step the window says it reached, by its name, as the window's `althar:startup` said it: the first screen
    /// drawn among them.
    pub fn stage(&self, stage: &str, duration_ms: Option<f64>, window_id: Option<u64>) {
        if stage.is_empty()
            || stage.len() > 60
            || !stage.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        {
            return;
        }
        self.mark(stage, duration_ms, window_id);
        if stage == "first-screen-drawn" {
            self.first_screen();
        }
    }

    /// The first screen is up, or none will be: what waits in the background may start, and the runtime is told.
    pub fn first_screen(&self) {
        let (drawn, changed) = &*self.drawn;
        {
            let mut drawn = drawn.lock().unwrap_or_else(|held| held.into_inner());
            if *drawn {
                return;
            }
            *drawn = true;
        }
        changed.notify_all();
        (self.tell_runtime)();
    }

    /// Whether the first screen is up, or none will be.
    pub fn drawn(&self) -> bool {
        *self.drawn.0.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// Returns once the first screen is up, or none will be: for a thread of the background's own.
    pub fn wait_drawn(&self) {
        let (drawn, changed) = &*self.drawn;
        let mut drawn = drawn.lock().unwrap_or_else(|held| held.into_inner());
        while !*drawn {
            drawn = changed.wait(drawn).unwrap_or_else(|held| held.into_inner());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;

    #[test]
    fn logs_each_step_and_lets_the_background_go_once_the_first_screen_is_drawn() {
        let dir = tempfile::tempdir().unwrap();
        let log = MainLog::open(dir.path());
        let told = Arc::new(AtomicUsize::new(0));
        let telling = told.clone();
        let launch = Launch::start(log.clone(), Instant::now(), move || {
            telling.fetch_add(1, Ordering::SeqCst);
        });
        let waiting = launch.clone();
        let background = std::thread::spawn(move || waiting.wait_drawn());
        launch.stage("Not A Stage", None, None);
        launch.stage("first-screen-drawn", Some(812.0), Some(1));
        launch.first_screen();
        background.join().unwrap();
        assert!(launch.drawn());
        assert_eq!(told.load(Ordering::SeqCst), 1);
        log.file.flush(Duration::from_secs(5));
        let text = std::fs::read_to_string(dir.path().join("main.log")).unwrap();
        assert!(text.contains("stage=process-start"));
        assert!(
            text.contains("stage=first-screen-drawn")
                && text.contains("duration_ms=812")
                && text.contains("window_id=1")
        );
        assert!(!text.contains("Not A Stage"));
    }
}
