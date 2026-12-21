//! When the helper runs (docs/plans/native.md, Processes): started as a page is about to open (on hover, so its
//! 0.4–1.2 s start is hidden), kept while any page is open, and stopped a little after the last page closes, which
//! gives back all of CEF's memory (about 355 MB for the first page). A page that opens in that little while keeps it.
//!
//! No clock and no process here: [`Lifetime`] is told what happened and when, and says what to do, so its rules are
//! tested as they are.

use std::time::{Duration, Instant};

/// How long the helper outlives its last page.
pub const LINGER: Duration = Duration::from_secs(30);
/// How long a start made early (on hover) is kept with no page opened.
pub const WARM: Duration = Duration::from_secs(10);

/// What the helper's keeper should do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Nothing,
    Start,
    Stop,
}

/// The helper's lifetime as pages open and close.
#[derive(Clone, Debug)]
pub struct Lifetime {
    running: bool,
    pages: usize,
    /// Since when nothing has kept it (no page, or only a warm start).
    idle_since: Option<Instant>,
    /// How long it may stay idle from then.
    linger: Duration,
}

impl Default for Lifetime {
    fn default() -> Self {
        Self::new()
    }
}

impl Lifetime {
    pub fn new() -> Self {
        Self {
            running: false,
            pages: 0,
            idle_since: None,
            linger: LINGER,
        }
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn pages(&self) -> usize {
        self.pages
    }

    /// A page is about to open (the pointer is over something that opens one): start early, kept a short while.
    pub fn warm(&mut self, now: Instant) -> Act {
        if self.running {
            if self.pages == 0 {
                self.idle_since = Some(now);
                self.linger = self.linger.max(WARM);
            }
            return Act::Nothing;
        }
        self.running = true;
        self.idle_since = Some(now);
        self.linger = WARM;
        Act::Start
    }

    /// A page opens.
    pub fn opened(&mut self) -> Act {
        self.pages += 1;
        self.idle_since = None;
        if self.running {
            Act::Nothing
        } else {
            self.running = true;
            Act::Start
        }
    }

    /// A page closes; the last one starts the wait before the helper stops.
    pub fn closed(&mut self, now: Instant) {
        self.pages = self.pages.saturating_sub(1);
        if self.pages == 0 && self.running {
            self.idle_since = Some(now);
            self.linger = LINGER;
        }
    }

    /// Looked at now and then: whether it is time to stop.
    pub fn tick(&mut self, now: Instant) -> Act {
        match self.idle_since {
            Some(since)
                if self.running && self.pages == 0 && now.duration_since(since) >= self.linger =>
            {
                self.running = false;
                self.idle_since = None;
                Act::Stop
            }
            _ => Act::Nothing,
        }
    }

    /// The helper went by itself (it crashed, or CEF couldn't start): every page with it.
    pub fn gone(&mut self) {
        self.running = false;
        self.pages = 0;
        self.idle_since = None;
    }

    /// When to look again, if anything waits on time.
    pub fn next_tick(&self) -> Option<Instant> {
        self.idle_since
            .filter(|_| self.running && self.pages == 0)
            .map(|since| since + self.linger)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_with_the_first_page_and_stops_a_little_after_the_last() {
        let start = Instant::now();
        let mut life = Lifetime::new();
        assert_eq!(life.opened(), Act::Start);
        assert_eq!(life.opened(), Act::Nothing);
        life.closed(start);
        assert_eq!(
            life.tick(start + LINGER * 2),
            Act::Nothing,
            "a page is still open"
        );
        life.closed(start);
        assert_eq!(life.next_tick(), Some(start + LINGER));
        assert_eq!(
            life.tick(start + LINGER - Duration::from_millis(1)),
            Act::Nothing
        );
        assert_eq!(life.tick(start + LINGER), Act::Stop);
        assert!(!life.running());
        assert_eq!(life.tick(start + LINGER * 3), Act::Nothing, "stops once");
    }

    #[test]
    fn a_page_opened_while_it_lingers_keeps_it() {
        let start = Instant::now();
        let mut life = Lifetime::new();
        life.opened();
        life.closed(start);
        assert_eq!(life.opened(), Act::Nothing, "still running");
        assert_eq!(life.tick(start + LINGER * 2), Act::Nothing);
    }

    #[test]
    fn a_warm_start_with_no_page_stops_sooner() {
        let start = Instant::now();
        let mut life = Lifetime::new();
        assert_eq!(life.warm(start), Act::Start);
        assert_eq!(life.warm(start), Act::Nothing);
        assert_eq!(life.tick(start + WARM), Act::Stop);
        // Warmed, then a page: kept until that page closes.
        assert_eq!(life.warm(start), Act::Start);
        assert_eq!(life.opened(), Act::Nothing);
        assert_eq!(life.tick(start + WARM * 10), Act::Nothing);
    }

    #[test]
    fn a_helper_that_went_starts_again_with_the_next_page() {
        let mut life = Lifetime::new();
        life.opened();
        life.gone();
        assert_eq!(life.pages(), 0);
        assert_eq!(life.opened(), Act::Start);
    }
}
