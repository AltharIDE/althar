//! The time the kit reads what it says relative to now by ("3 min ago", "due tomorrow"), and the zone it shows a time
//! of day in: the system's, or fixed. The gallery fixes both at the instant its stories were exported and at UTC
//! (`crates/gallery/data/README.md`, "How the values are made"), so a story's dates read as the web kit's did when
//! its values were made, whenever it is drawn.

use std::sync::RwLock;

use jiff::{Timestamp, tz::TimeZone};

/// The instant and zone fixed in place of the system's, if any.
static FIXED: RwLock<Option<(Timestamp, TimeZone)>> = RwLock::new(None);

/// Now: the fixed instant, or the system's clock.
pub fn now() -> Timestamp {
    match &*FIXED
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
    {
        Some((at, _)) => *at,
        None => Timestamp::now(),
    }
}

/// The zone a time of day is shown in: the fixed one, or the system's.
pub fn zone() -> TimeZone {
    match &*FIXED
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
    {
        Some((_, zone)) => zone.clone(),
        None => TimeZone::system(),
    }
}

/// Reads `at` as now, in `zone`, until [`unfix`].
pub fn fix(at: Timestamp, zone: TimeZone) {
    *FIXED
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((at, zone));
}

/// Reads the system's clock and zone again.
pub fn unfix() {
    *FIXED
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}

/// Runs `f` with the clock still at now, and then as it was: what says how long is left or ago says the same all through it.
pub fn still<R>(f: impl FnOnce() -> R) -> R {
    let (at, zone) = (now(), zone());
    let before = FIXED
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .replace((at, zone));
    let made = f();
    *FIXED
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = before;
    made
}

#[cfg(test)]
mod tests {
    use jiff::{Timestamp, tz::TimeZone};

    use super::{fix, now, still, unfix, zone};

    #[test]
    fn a_fixed_clock_reads_its_instant_and_zone_until_unfixed() {
        let at: Timestamp = "2026-12-10T12:00:00Z".parse().unwrap();
        fix(at, TimeZone::UTC);
        assert_eq!(now(), at);
        assert_eq!(zone(), TimeZone::UTC);
        // Still, it goes on as it was after: fixed, or not.
        assert_eq!(still(now), at);
        assert_eq!(now(), at);
        unfix();
        assert_ne!(now(), at);
        let (one, other) = still(|| (now(), now()));
        assert_eq!(one, other);
        assert_ne!(now(), other);
    }
}
