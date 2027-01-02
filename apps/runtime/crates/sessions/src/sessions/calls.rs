//! The starts under way on each thread, and what calls them off (`startCall`, `callOffWaits`, packages/runtime/src/sessions/
//! sessionConnections.ts): a stop calls each off at once, however far it got, without the thread's lock the start holds, so
//! a stop never waits on what a start waits on. A stop is counted too, so a start asked for before it is never handed on
//! after it. A start's end and a stop are each one step here: whichever comes first holds, and neither is lost.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::Latch;
use althar_rt_store::live::TurnStopper;

use super::errors::{STOPPED_STARTING, SessionError, SessionFailed};
use super::running::StopReason;

/// A start's own word that it was called off.
#[derive(Default)]
struct Off {
    is: Latch,
    /// By its thread's stop, whatever else: the runtime closing leaves it for the next launch, a stop doesn't.
    by_stop: AtomicBool,
}

impl Off {
    fn stopped(&self) {
        self.by_stop.store(true, Ordering::SeqCst);
        self.is.open();
    }
}

#[derive(Default)]
struct OnThread {
    stops: u64,
    /// Who stopped it last, for what that stop called off, which stops itself.
    stopper: Option<TurnStopper>,
    under_way: Vec<Arc<Off>>,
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
    off: Arc<Off>,
    holds: bool,
}

/// What a stop did to the starts under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stopped {
    /// It called one off.
    pub called_off: bool,
    /// One it called off holds the thread's lock: it lets go of all it started itself, so nobody waits for it.
    pub holds: bool,
}

impl Calls {
    fn lock(&self) -> MutexGuard<'_, All> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The thread's stops so far.
    pub fn stops(&self, thread_id: &str) -> u64 {
        self.lock().threads.get(thread_id).map_or(0, |on| on.stops)
    }

    /// Whether the thread was stopped since its stops counted `since`, or the runtime stops.
    pub fn stopped_since(&self, thread_id: &str, since: u64) -> bool {
        let all = self.lock();
        all.closed || all.threads.get(thread_id).map_or(0, |on| on.stops) != since
    }

    /// Whether the runtime stops.
    pub fn are_closed(&self) -> bool {
        self.lock().closed
    }

    /// Who stopped the thread last.
    pub fn stopper(&self, thread_id: &str) -> Option<TurnStopper> {
        self.lock().threads.get(thread_id).and_then(|on| on.stopper)
    }

    /// Counts a stop by `by`, and calls off every start under way on the thread.
    pub fn stop(&self, thread_id: &str, by: Option<TurnStopper>) -> Stopped {
        let mut all = self.lock();
        let on = all.threads.entry(thread_id.to_owned()).or_default();
        on.stops += 1;
        on.stopper = by;
        for call in &on.under_way {
            call.stopped();
        }
        Stopped {
            called_off: !on.under_way.is_empty(),
            holds: on.holding > 0,
        }
    }

    /// Calls off every start there is, and every one from here on: the runtime stops, and the next launch carries on what
    /// they were for. The threads they are on.
    pub fn close(&self) -> Vec<String> {
        let mut all = self.lock();
        all.closed = true;
        let mut starting = Vec::new();
        for (thread, on) in &all.threads {
            for call in &on.under_way {
                call.is.open();
            }
            if !on.under_way.is_empty() {
                starting.push(thread.clone());
            }
        }
        starting
    }

    /// A start asked for now, that hasn't the thread's lock yet: with the thread's stops as it was asked for.
    pub fn asked(&self, thread_id: &str) -> (StartCall, u64) {
        let mut all = self.lock();
        let since = all.threads.get(thread_id).map_or(0, |on| on.stops);
        (self.begin(&mut all, thread_id, since, false), since)
    }

    /// A start that waits for its worker, asked for as its thread's stops counted `since`: it has no lock.
    pub fn waits(&self, thread_id: &str, since: u64) -> StartCall {
        self.begin(&mut self.lock(), thread_id, since, false)
    }

    /// A start that has the thread's lock from here, asked for as its stops counted `since`: called off at once where one
    /// came meanwhile.
    pub fn start(&self, thread_id: &str, since: u64) -> StartCall {
        self.begin(&mut self.lock(), thread_id, since, true)
    }

    fn begin(&self, all: &mut All, thread_id: &str, since: u64, holds: bool) -> StartCall {
        let off = Arc::new(Off::default());
        let closed = all.closed;
        let on = all.threads.entry(thread_id.to_owned()).or_default();
        on.under_way.push(off.clone());
        on.holding += usize::from(holds);
        if on.stops != since {
            off.stopped();
        } else if closed {
            off.is.open();
        }
        StartCall {
            calls: self.clone(),
            thread_id: thread_id.to_owned(),
            off,
            holds,
        }
    }
}

impl StartCall {
    /// Whether its thread was stopped since it was asked for, or the runtime stops.
    pub fn is_off(&self) -> bool {
        self.off.is.is_open()
    }

    /// Whether only the runtime stopping called it off: what it was for goes on in the next launch.
    pub fn is_quit(&self) -> bool {
        self.is_off() && !self.off.by_stop.load(Ordering::SeqCst)
    }

    /// Over once a stop calls it off.
    pub async fn off(&self) {
        self.off.is.wait().await;
    }

    /// The failure of a start called off, in `words`.
    pub fn failure(&self, agent_id: &str, words: &str) -> SessionFailed {
        SessionFailed {
            quit: self.is_quit(),
            ..SessionFailed::stopped(agent_id, words)
        }
    }

    /// Fails where it was called off.
    pub fn still_wanted(&self, agent_id: &str) -> Result<(), SessionError> {
        if self.is_off() {
            return Err(self.failure(agent_id, STOPPED_STARTING).into());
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
            () = self.off() => Err(self.failure(agent_id, STOPPED_STARTING).into()),
            done = work => done,
        }
    }

    /// The start is over: its session has the thread, and a stop from here is the session's. Why it is to stop at once,
    /// where one came first.
    pub fn over(self) -> Option<StopReason> {
        let mut all = self.calls.lock();
        self.leave(&mut all);
        match (self.is_off(), self.is_quit()) {
            (false, _) => None,
            (true, true) => Some(StopReason::Shutdown),
            (true, false) => {
                let on = all.threads.get(&self.thread_id);
                Some(StopReason::Stopped(on.and_then(|on| on.stopper)))
            }
        }
    }

    fn leave(&self, all: &mut All) {
        let Some(on) = all.threads.get_mut(&self.thread_id) else {
            return;
        };
        let before = on.under_way.len();
        on.under_way.retain(|one| !Arc::ptr_eq(one, &self.off));
        if on.under_way.len() < before {
            on.holding -= usize::from(self.holds);
        }
    }
}

impl Drop for StartCall {
    fn drop(&mut self) {
        self.leave(&mut self.calls.lock());
    }
}

#[cfg(test)]
mod tests {
    use super::{Calls, StopReason, Stopped, TurnStopper};

    const NOTHING: Stopped = Stopped {
        called_off: false,
        holds: false,
    };

    #[test]
    fn a_stop_calls_off_what_was_asked_for_before_it_and_nothing_after() {
        let calls = Calls::default();
        let (waiting, since) = calls.asked("thr_a");
        let first = calls.start("thr_a", since);
        let beside = calls.start("thr_b", 0);
        assert!(!first.is_off());
        let stopped = calls.stop("thr_a", Some(TurnStopper::Person));
        assert!(stopped.called_off && stopped.holds);
        assert!(first.is_off() && waiting.is_off() && !beside.is_off());
        drop(first);
        // One asked for that hasn't the thread yet is called off too, and the stop needn't wait for it.
        let stopped = calls.stop("thr_a", Some(TurnStopper::Person));
        assert!(stopped.called_off && !stopped.holds);
        drop(waiting);
        // One asked for before the stop, that only starts now.
        assert!(calls.start("thr_a", since).is_off());
        assert_eq!(calls.stop("thr_a", Some(TurnStopper::Person)), NOTHING);
        let again = calls.start("thr_a", calls.stops("thr_a"));
        assert!(!again.is_off());
        assert!(calls.stopped_since("thr_a", since));
    }

    #[test]
    fn a_stop_is_the_starts_or_its_sessions_and_never_lost_between() {
        let calls = Calls::default();
        let call = calls.start("thr_a", 0);
        assert!(calls.stop("thr_a", Some(TurnStopper::Person)).holds);
        let person = StopReason::Stopped(Some(TurnStopper::Person));
        assert_eq!(call.over(), Some(person));
        // Over, a stop is the session's: it says it called nothing off, so whoever stops looks for the session.
        let call = calls.start("thr_a", 1);
        assert_eq!(call.over(), None);
        assert_eq!(calls.stop("thr_a", Some(TurnStopper::Person)), NOTHING);
    }

    #[test]
    fn quitting_calls_every_start_off_but_as_no_stop() {
        let calls = Calls::default();
        let (first, second) = (calls.start("thr_a", 0), calls.start("thr_b", 0));
        let mut starting = calls.close();
        starting.sort();
        assert_eq!(starting, ["thr_a", "thr_b"]);
        assert!(first.is_quit() && calls.start("thr_c", 0).is_quit());
        assert_eq!(first.over(), Some(StopReason::Shutdown));
        // The person's own word is a stop, as Althar quits too.
        calls.stop("thr_b", None);
        assert!(second.is_off() && !second.is_quit());
        assert_eq!(second.over(), Some(StopReason::Stopped(None)));
    }
}
