//! When the system's keyring may ask the person: a Mac's Keychain wants their password for what another build of Althar
//! kept, and Linux's may be locked. The first ask comes as the app starts, over the light and the mark its window opens
//! under, which is the one time a person sees them. So what opens by itself waits until they have gone and a moment
//! more, and only where there is a question to put: a keyring that answers without one is never waited with.

use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long after the window has opened the question comes: what it opened onto is seen first.
const BREATH: Duration = Duration::from_millis(1_200);

/// The longest a question waits, whatever the window does: the runtime gives up on an answer after 15 seconds.
const MOST: Duration = Duration::from_secs(10);

/// Until when questions wait, if they do.
struct Asks {
    until: Mutex<Option<Instant>>,
    changed: Condvar,
}

static ASKS: Asks = Asks::new();

impl Asks {
    const fn new() -> Asks {
        Asks {
            until: Mutex::new(None),
            changed: Condvar::new(),
        }
    }

    fn until(&self) -> MutexGuard<'_, Option<Instant>> {
        self.until.lock().unwrap_or_else(|held| held.into_inner())
    }

    fn hold(&self, most: Duration) {
        *self.until() = Some(Instant::now() + most);
    }

    /// Never later than they would have come.
    fn after(&self, breath: Duration) {
        let mut until = self.until();
        *until = until.map(|until| until.min(Instant::now() + breath));
        self.changed.notify_all();
    }

    fn wait(&self) {
        let mut until = self.until();
        while let Some(left) = until.and_then(|until| until.checked_duration_since(Instant::now()))
            && !left.is_zero()
        {
            until = (self.changed.wait_timeout(until, left))
                .unwrap_or_else(|held| held.into_inner())
                .0;
        }
        *until = None;
    }
}

/// A window is about to open: questions wait for it.
pub fn hold() {
    ASKS.hold(MOST);
}

/// The window has opened: nothing plays over it any more. Said again, it changes nothing.
pub fn opened() {
    ASKS.after(BREATH);
}

/// Waits until a question may be put.
pub(super) fn wait() {
    ASKS.wait();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    const LONG: Duration = Duration::from_secs(60);

    #[test]
    fn a_question_waits_for_the_window_and_a_moment_more() {
        let asks = Arc::new(Asks::new());
        asks.hold(LONG);
        let asking = asks.clone();
        let put = std::thread::spawn(move || {
            asking.wait();
            Instant::now()
        });
        let breath = Duration::from_millis(50);
        let opened = Instant::now();
        asks.after(breath);
        // Said again as the window is drawn again, it puts nothing off.
        asks.after(LONG);
        let put = put.join().unwrap();
        assert!(put >= opened + breath && put < opened + LONG);
        asks.wait();
    }

    #[test]
    fn a_question_comes_though_no_window_ever_says_it_opened() {
        let asks = Asks::new();
        let (from, most) = (Instant::now(), Duration::from_millis(40));
        asks.hold(most);
        asks.wait();
        assert!(from.elapsed() >= most);
    }

    #[test]
    fn nothing_waits_where_no_window_opens_and_after_one_did() {
        let (asks, from) = (Asks::new(), Instant::now());
        asks.wait();
        asks.after(LONG);
        asks.wait();
        assert!(from.elapsed() < LONG);
    }
}
