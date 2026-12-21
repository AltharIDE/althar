//! `primitives/MergeFeel`'s `feel.ts`, the part every merge shares: when a landing plays in full and when it settles
//! quietly. The layer that plays a merge over its card (the dot that goes up into where it stands, the landing's
//! burst, the card's ring) waits for the cards it is drawn in, a board card's, a change set's and a small change's,
//! and for a way to find in a card where Merge was and where its merge now stands (the web's `data-merge` and
//! `data-merge-target`); Merge's own answer to a press is [`crate::primitives::MergeButton`]'s.

use std::time::{Duration, Instant};

/// Landings closer than this after another are quiet: one celebrates, the rest settle.
pub const CALM: Duration = Duration::from_millis(3000);
/// Landings this close together came in one read: they settle one after another, down the page.
pub const BATCH: Duration = Duration::from_millis(120);
/// How long each landing of one read waits after the one before it, for the first six.
pub const STAGGER: Duration = Duration::from_millis(90);

/// How a landing plays: in full or quietly, and after how long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landing {
    pub loud: bool,
    pub delay: Duration,
}

/// Whether each landing is loud, and how long it waits: the first seen after a quiet spell plays in full, those after
/// it settle quietly; those read at once settle one after another. One landing nobody can see is quiet and leaves the
/// spell as it was (feel.ts's `landings`).
#[derive(Clone, Debug, Default)]
pub struct Landings {
    last: Option<Instant>,
    start: Option<Instant>,
    read: u32,
}

impl Landings {
    pub fn new() -> Landings {
        Landings::default()
    }

    /// A landing at `at`, `seen` where its card is in view.
    pub fn land(&mut self, at: Instant, seen: bool) -> Landing {
        match self.start {
            Some(start) if at.saturating_duration_since(start) <= BATCH => self.read += 1,
            _ => {
                self.start = Some(at);
                self.read = 0;
            }
        }
        let delay = STAGGER * self.read.min(6);
        if !seen {
            return Landing { loud: false, delay };
        }
        let loud = self
            .last
            .is_none_or(|last| at.saturating_duration_since(last) > CALM);
        self.last = Some(at);
        Landing { loud, delay }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Landings;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_first_seen_plays_in_full_and_the_rest_quietly_until_a_quiet_spell() {
        let start = Instant::now();
        let mut land = Landings::new();
        let first = land.land(start, true);
        assert!(first.loud);
        assert_eq!(first.delay, Duration::ZERO);
        assert!(!land.land(start + ms(1000), true).loud);
        // Each landing seen keeps the spell going.
        assert!(!land.land(start + ms(3500), true).loud);
        assert!(land.land(start + ms(7000), true).loud);
    }

    #[test]
    fn a_landing_nobody_sees_keeps_the_spell_as_it_was() {
        let start = Instant::now();
        let mut land = Landings::new();
        assert!(!land.land(start, false).loud);
        assert!(land.land(start + ms(500), true).loud);
    }

    #[test]
    fn those_read_at_once_settle_one_after_another() {
        let start = Instant::now();
        let mut land = Landings::new();
        let delays: Vec<Duration> = (0..3).map(|_| land.land(start, true).delay).collect();
        assert_eq!(delays, [ms(0), ms(90), ms(180)]);
        assert_eq!(land.land(start + ms(1000), true).delay, Duration::ZERO);
    }
}
