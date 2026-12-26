//! What the shell does when the runtime has exited, as Electron's main does (apps/desktop/src/main/runtimeProcess/
//! restarts.ts): nothing while quitting, or after a store it can't serve, which the windows say; start it again after a
//! crash, which reconciliation makes safe; and give up once it has crashed more than three times in a minute.

use std::time::{Duration, Instant};

/// Restarts allowed within a minute before a crashing runtime ends the app instead.
pub const RESTARTS_PER_MINUTE: usize = 3;
const MINUTE: Duration = Duration::from_secs(60);

/// What follows the runtime's exit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterExit {
    /// Nothing: the app is quitting, or the store can't be served.
    Stay,
    /// A runtime starts again; each window connects again.
    Restart,
    /// It keeps stopping: the app says so and quits.
    GiveUp,
}

/// Why the runtime exited, as far as the shell knows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Exited {
    /// The app asked it to stop.
    pub quitting: bool,
    /// It stopped itself on a store it can't serve: started again, it would say the same.
    pub stopped: bool,
    /// The person asked to try a profile in use again: it was stopped so a new one starts.
    pub retrying: bool,
}

/// The runtime's restarts within the last minute, and what to do as it exits.
#[derive(Debug, Default)]
pub struct Restarts {
    recent: Vec<Instant>,
}

impl Restarts {
    pub fn after(&mut self, exited: Exited, now: Instant) -> AfterExit {
        if exited.quitting {
            return AfterExit::Stay;
        }
        if exited.retrying {
            return AfterExit::Restart;
        }
        if exited.stopped {
            return AfterExit::Stay;
        }
        self.recent
            .retain(|at| now.saturating_duration_since(*at) <= MINUTE);
        self.recent.push(now);
        if self.recent.len() <= RESTARTS_PER_MINUTE {
            AfterExit::Restart
        } else {
            AfterExit::GiveUp
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_a_crashed_runtime_again_three_times_in_a_minute_and_gives_up_on_the_fourth() {
        let start = Instant::now();
        let mut restarts = Restarts::default();
        let crashed = Exited::default();
        for second in [0, 10, 20] {
            assert_eq!(
                restarts.after(crashed, start + Duration::from_secs(second)),
                AfterExit::Restart
            );
        }
        assert_eq!(
            restarts.after(crashed, start + Duration::from_secs(30)),
            AfterExit::GiveUp
        );
    }

    #[test]
    fn forgets_crashes_older_than_a_minute() {
        let start = Instant::now();
        let mut restarts = Restarts::default();
        let crashed = Exited::default();
        for second in [0, 10, 20, 81, 82] {
            assert_eq!(
                restarts.after(crashed, start + Duration::from_secs(second)),
                AfterExit::Restart
            );
        }
    }

    #[test]
    fn stays_down_while_quitting_or_on_a_store_it_cant_serve_and_starts_again_when_asked_to_try() {
        let now = Instant::now();
        let mut restarts = Restarts::default();
        assert_eq!(
            restarts.after(
                Exited {
                    quitting: true,
                    ..Default::default()
                },
                now
            ),
            AfterExit::Stay
        );
        assert_eq!(
            restarts.after(
                Exited {
                    stopped: true,
                    ..Default::default()
                },
                now
            ),
            AfterExit::Stay
        );
        assert_eq!(
            restarts.after(
                Exited {
                    stopped: true,
                    retrying: true,
                    ..Default::default()
                },
                now
            ),
            AfterExit::Restart
        );
        assert_eq!(
            restarts.after(
                Exited {
                    quitting: true,
                    retrying: true,
                    ..Default::default()
                },
                now
            ),
            AfterExit::Stay
        );
    }
}
