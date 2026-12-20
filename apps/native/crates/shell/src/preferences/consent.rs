//! Usage data's and crash reports' consent as each switch changes (apps/desktop/src/main/preferences/crashConsent.ts):
//! reporting pauses as soon as a new choice arrives, before its file is written. Only the latest write may resume it,
//! by the choice actually kept, a failed write's too. Each change moves the generation on, so what was asked before it
//! never goes after.

use std::sync::{Arc, Mutex};

#[derive(Debug, Default)]
pub struct Consent {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    generation: u64,
    request: u64,
    paused: bool,
}

impl Consent {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// Whether reporting may go, by the choice as it stands now.
    pub fn allowed(&self, choice: bool) -> bool {
        !self.state().paused && choice
    }

    pub fn generation(&self) -> u64 {
        self.state().generation
    }

    /// A new choice is coming: paused until it is kept, and what was asked before it is let go.
    pub fn changing(self: &Arc<Self>) -> Changing {
        let mut state = self.state();
        state.request += 1;
        state.generation += 1;
        state.paused = true;
        Changing {
            consent: self.clone(),
            own: state.request,
            finished: false,
        }
    }
}

/// A change on its way: finished once its choice is kept, or its write failed.
pub struct Changing {
    consent: Arc<Consent>,
    own: u64,
    finished: bool,
}

impl Changing {
    /// Goes on, unless a newer change came meanwhile: that one's finishing does. A second finish changes nothing.
    pub fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        let mut state = self.consent.state();
        if self.own != state.request {
            return;
        }
        state.generation += 1;
        state.paused = false;
    }
}

/// Whether the person asked every tool on this computer to send nothing, as consoledonottrack.com has it.
pub fn do_not_track(env: &dyn Fn(&str) -> Option<String>) -> bool {
    env("DO_NOT_TRACK")
        .is_some_and(|said| matches!(said.trim().to_lowercase().as_str(), "1" | "true" | "yes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_before_an_off_choice_is_written_and_stays_off_once_it_is_kept() {
        let consent = Arc::new(Consent::default());
        let before = consent.generation();
        assert!(consent.allowed(true));
        let mut finish = consent.changing();
        assert!(!consent.allowed(true));
        assert_ne!(consent.generation(), before);
        finish.finish();
        assert!(!consent.allowed(false));
    }

    #[test]
    fn enables_only_after_an_on_choice_has_been_kept() {
        let consent = Arc::new(Consent::default());
        let mut finish = consent.changing();
        assert!(!consent.allowed(true));
        finish.finish();
        assert!(consent.allowed(true));
    }

    #[test]
    fn never_lets_an_earlier_on_write_undo_a_newer_pending_off_choice() {
        let consent = Arc::new(Consent::default());
        let mut on = consent.changing();
        let mut off = consent.changing();
        let pending = consent.generation();
        on.finish();
        assert!(!consent.allowed(true));
        assert_eq!(consent.generation(), pending);
        off.finish();
        assert!(!consent.allowed(false));
    }

    #[test]
    fn allows_a_newer_on_write_to_follow_off_without_reviving_reports_from_before_it() {
        let consent = Arc::new(Consent::default());
        let before = consent.generation();
        let mut off = consent.changing();
        let mut on = consent.changing();
        off.finish();
        assert!(!consent.allowed(false));
        on.finish();
        assert!(consent.allowed(true));
        assert_ne!(consent.generation(), before);
    }

    #[test]
    fn uses_the_actual_preference_after_a_failed_write_and_finishing_twice_changes_nothing() {
        let consent = Arc::new(Consent::default());
        let before = consent.generation();
        let mut finish = consent.changing();
        assert!(!consent.allowed(true));
        finish.finish();
        assert!(consent.allowed(true));
        let after = consent.generation();
        assert_ne!(after, before);
        finish.finish();
        assert_eq!(consent.generation(), after);
    }

    #[test]
    fn cannot_enable_reporting_when_do_not_track_says_so() {
        let env = |value: &'static str| {
            move |name: &str| (name == "DO_NOT_TRACK").then(|| value.to_owned())
        };
        assert!(do_not_track(&env(" Yes ")));
        assert!(do_not_track(&env("1")));
        assert!(!do_not_track(&env("0")));
        assert!(!do_not_track(&|_| None));
        let consent = Arc::new(Consent::default());
        consent.changing().finish();
        assert!(!consent.allowed(!do_not_track(&env("true"))));
    }
}
