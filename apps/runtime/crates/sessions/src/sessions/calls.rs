//! The starts under way on each thread, and what calls them off (`startCall`, `callOffWaits`, packages/runtime/src/sessions/
//! sessionConnections.ts): a stop calls each off at once, however far it got, without the thread's lock the start holds, so
//! a stop never waits on what a start waits on. A stop is counted too, so a start asked for before it is never handed on
//! after it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::Latch;

use super::errors::{STOPPED_STARTING, SessionError, SessionFailed};

#[derive(Default)]
struct OnThread {
    stops: u64,
    /// Open once its start is called off, for each under way.
    under_way: Vec<Arc<Latch>>,
    /// How many of them hold the thread's lock, past finding nothing running there.
    holding: usize,
}

#[derive(Default)]
struct All {
    threads: HashMap<String, OnThread>,
    /// The runtime stops: whatever starts from here is called off at once.
    closed: bool,
}

/// The starts and the stops, by thread. Cloning it shares it.
#[derive(Clone, Default)]
pub(super) struct Calls(Arc<Mutex<All>>);

/// A start under way, for as long as it is held: let go of, its stop is no longer the start's.
pub(super) struct StartCall {
    calls: Calls,
    thread_id: String,
    called_off: Arc<Latch>,
    holds: bool,
}

impl Calls {
    fn lock(&self) -> MutexGuard<'_, All> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The thread's stops so far.
    pub fn stops(&self, thread_id: &str) -> u64 {
        self.lock().threads.get(thread_id).map_or(0, |on| on.stops)
    }

    /// Whether the thread was stopped since its stops counted `since`.
    pub fn stopped_since(&self, thread_id: &str, since: u64) -> bool {
        self.stops(thread_id) != since
    }

    /// Whether a start under way holds the thread: its stop then answers without waiting for the lock.
    pub fn holds(&self, thread_id: &str) -> bool {
        self.lock()
            .threads
            .get(thread_id)
            .is_some_and(|on| on.holding > 0)
    }

    /// Counts a stop, and calls off every start under way on the thread.
    pub fn stop(&self, thread_id: &str) {
        let mut all = self.lock();
        let on = all.threads.entry(thread_id.to_owned()).or_default();
        on.stops += 1;
        for call in &on.under_way {
            call.open();
        }
    }

    /// Calls off every start there is, and every one from here on: the runtime stops. The threads one holds.
    pub fn close(&self) -> Vec<String> {
        let mut all = self.lock();
        all.closed = true;
        let mut held = Vec::new();
        for (thread, on) in &mut all.threads {
            on.stops += 1;
            for call in &on.under_way {
                call.open();
            }
            if !on.under_way.is_empty() {
                held.push(thread.clone());
            }
        }
        held
    }

    /// A start under way from here, asked for as the thread's stops counted `since`: called off at once where one came
    /// meanwhile. `holds` where it has the thread's lock.
    pub fn start(&self, thread_id: &str, since: u64, holds: bool) -> StartCall {
        let called_off = Arc::new(Latch::default());
        let mut all = self.lock();
        let closed = all.closed;
        let on = all.threads.entry(thread_id.to_owned()).or_default();
        on.under_way.push(called_off.clone());
        on.holding += usize::from(holds);
        if closed || on.stops != since {
            called_off.open();
        }
        StartCall {
            calls: self.clone(),
            thread_id: thread_id.to_owned(),
            called_off,
            holds,
        }
    }
}

impl StartCall {
    /// Whether its thread was stopped since it was asked for.
    pub fn is_off(&self) -> bool {
        self.called_off.is_open()
    }

    /// Over once a stop calls it off.
    pub async fn off(&self) {
        self.called_off.wait().await;
    }

    /// Fails where it was called off.
    pub fn still_wanted(&self, agent_id: &str) -> Result<(), SessionError> {
        if self.is_off() {
            return Err(SessionFailed::stopped(agent_id, STOPPED_STARTING).into());
        }
        Ok(())
    }

    /// Does some of the start, unless a stop calls it off meanwhile.
    pub async fn unless_off<T>(
        &self,
        agent_id: &str,
        work: impl Future<Output = Result<T, SessionError>>,
    ) -> Result<T, SessionError> {
        tokio::select! {
            biased;
            () = self.off() => Err(SessionFailed::stopped(agent_id, STOPPED_STARTING).into()),
            done = work => done,
        }
    }
}

impl Drop for StartCall {
    fn drop(&mut self) {
        let mut all = self.calls.lock();
        let Some(on) = all.threads.get_mut(&self.thread_id) else {
            return;
        };
        on.under_way
            .retain(|one| !Arc::ptr_eq(one, &self.called_off));
        on.holding -= usize::from(self.holds);
    }
}

#[cfg(test)]
mod tests {
    use super::Calls;

    #[test]
    fn a_stop_calls_off_what_was_asked_for_before_it_and_nothing_after() {
        let calls = Calls::default();
        let since = calls.stops("thr_a");
        let first = calls.start("thr_a", since, true);
        let beside = calls.start("thr_b", 0, true);
        assert!(calls.holds("thr_a") && !first.is_off());
        calls.stop("thr_a");
        assert!(first.is_off() && !beside.is_off());
        // One asked for before the stop, that only starts now.
        assert!(calls.start("thr_a", since, false).is_off());
        drop(first);
        assert!(!calls.holds("thr_a"));
        let again = calls.start("thr_a", calls.stops("thr_a"), true);
        assert!(!again.is_off());
        assert!(calls.stopped_since("thr_a", since));
    }
}
