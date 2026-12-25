//! When a window opens under Althar's light and mark ([`Launch`](althar_kit_screens::Launch)), as the web's page does
//! (apps/desktop/src/renderer/main.tsx): once, onto the first it has to show.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long what comes first is waited for, once connected: past it, what there is is shown, as a read may never come.
const LONGEST: Duration = Duration::from_secs(5);

/// Whether a window opens under the light and the mark: always, but in an app the end-to-end specs drive, where one that
/// is about it asks for it (`ALTHAR_LAUNCH=play`) and the rest go straight to what they are about.
fn launches() -> bool {
    #[cfg(feature = "test-hooks")]
    if std::env::var_os("ALTHAR_DRIVER").is_some() {
        return std::env::var("ALTHAR_LAUNCH").is_ok_and(|asked| asked == "play");
    }
    true
}

/// How far the window's opening is: what it opens onto is waited for, is there, or can't be shown.
#[derive(Clone, Copy, PartialEq)]
pub enum Opens {
    Waits,
    Ready,
    /// A page says why it doesn't open, which nothing plays over.
    Says,
}

/// When the window opens under the light and the mark: once, as it first has something to open onto.
pub struct Opening {
    plays: bool,
    /// It has had something to open onto.
    reached: bool,
    /// Since when it has been connected, not yet knowing what comes first.
    unknown: Option<Instant>,
    /// This computer's couldn't open before: tried again, as the web's page is loaded again, the mark is there a moment.
    again: bool,
    /// Whether the light and the mark are over the window, until they say they went.
    under: Rc<Cell<bool>>,
}

impl Opening {
    pub fn of_a_window() -> Opening {
        Opening::new(launches())
    }

    fn new(plays: bool) -> Opening {
        Opening {
            plays,
            reached: false,
            unknown: None,
            again: false,
            under: Rc::new(Cell::new(plays)),
        }
    }

    /// Whether what it opens onto is settled: it has it, or it opens under nothing.
    pub fn settled(&self) -> bool {
        self.reached || !self.plays
    }

    /// `opens`, waited with until it is `known` whether the home or the welcome comes first, which neither shows under the
    /// paper before the other.
    pub fn onto(&mut self, opens: Opens, known: bool, now: Instant) -> Opens {
        if opens != Opens::Ready || known || self.reached {
            return opens;
        }
        let since = *self.unknown.get_or_insert(now);
        match now.saturating_duration_since(since) < LONGEST {
            true => Opens::Waits,
            false => Opens::Ready,
        }
    }

    /// How much longer what comes first is waited for, where it is: nothing else may draw the window by then.
    pub fn waits(&self, now: Instant) -> Option<Duration> {
        let since = self.unknown.filter(|_| !self.settled())?;
        LONGEST
            .checked_sub(now.saturating_duration_since(since))
            .filter(|left| !left.is_zero())
    }

    /// Whether the light and the mark are over the window still: a press meets them, not what is behind.
    pub fn under(&self) -> bool {
        self.under.get()
    }

    /// Said by the light and the mark once they have gone.
    pub fn over(&self) -> impl Fn() + 'static {
        let under = self.under.clone();
        move || under.set(false)
    }

    /// Whether it plays now, and what: `ready` to open, and at once (`quick`) where there is something to come back to.
    /// A page that says why nothing opens, or how a workspace elsewhere does, has nothing over it: what opens after is
    /// opened onto then.
    pub fn now(&mut self, opens: Opens, here: bool, comes_back: bool) -> Option<(bool, bool)> {
        if opens == Opens::Says {
            // What was opened onto and went is no opening when it is back.
            self.plays &= !self.reached;
            self.again |= here;
            self.under.set(false);
            return None;
        }
        // Back over a page that said why nothing opened; once it has opened, only its light says when it is over.
        if !self.reached {
            self.under.set(self.plays);
        }
        self.reached |= opens == Opens::Ready;
        (self.plays).then_some((opens == Opens::Ready, comes_back || self.again))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_opens_once_under_the_light_and_at_once_onto_projects() {
        let mut first = Opening::new(true);
        assert_eq!(first.now(Opens::Waits, true, false), Some((false, false)));
        assert_eq!(first.now(Opens::Ready, true, false), Some((true, false)));
        let mut back = Opening::new(true);
        assert_eq!(back.now(Opens::Ready, true, true), Some((true, true)));
        assert_eq!(Opening::new(false).now(Opens::Ready, true, true), None);
    }

    #[test]
    fn a_window_is_under_the_light_until_it_says_it_went() {
        let mut window = Opening::new(true);
        assert!(window.under());
        window.now(Opens::Waits, true, false);
        window.now(Opens::Says, true, false);
        assert!(!window.under());
        window.now(Opens::Waits, true, false);
        window.now(Opens::Ready, true, false);
        assert!(window.under());
        window.over()();
        window.now(Opens::Ready, true, false);
        assert!(!window.under());
        assert!(!Opening::new(false).under());
    }

    #[test]
    fn one_that_could_not_open_opens_at_once_when_tried_again() {
        let mut window = Opening::new(true);
        assert_eq!(window.now(Opens::Says, true, false), None);
        assert_eq!(window.now(Opens::Waits, true, false), Some((false, true)));
        assert_eq!(window.now(Opens::Ready, true, false), Some((true, true)));
    }

    #[test]
    fn a_workspace_elsewhere_is_opened_onto_once_it_has_shown_how_it_connects() {
        let mut window = Opening::new(true);
        assert_eq!(window.now(Opens::Says, false, false), None);
        assert_eq!(window.now(Opens::Ready, false, false), Some((true, false)));
    }

    #[test]
    fn what_stopped_once_it_was_open_is_no_opening_when_it_is_back() {
        let mut window = Opening::new(true);
        window.now(Opens::Ready, true, true);
        assert_eq!(window.now(Opens::Says, true, true), None);
        assert_eq!(window.now(Opens::Ready, true, true), None);
    }

    #[test]
    fn it_opens_onto_what_comes_first_once_that_is_known_and_not_for_ever() {
        let (mut window, start) = (Opening::new(true), Instant::now());
        let after = |ms| start + Duration::from_millis(ms);
        assert!(window.onto(Opens::Waits, false, start) == Opens::Waits);
        assert!(window.onto(Opens::Ready, false, start) == Opens::Waits);
        assert!(window.onto(Opens::Ready, true, after(40)) == Opens::Ready);
        assert!(window.onto(Opens::Ready, false, after(4_900)) == Opens::Waits);
        assert!(window.onto(Opens::Ready, false, after(5_100)) == Opens::Ready);
        assert!(window.onto(Opens::Says, false, start) == Opens::Says);
    }

    #[test]
    fn it_says_how_long_it_still_waits_to_know_what_comes_first() {
        let mut window = Opening::new(true);
        let began = Instant::now();
        let at = |ms| began + Duration::from_millis(ms);
        assert_eq!(window.waits(at(0)), None);
        assert!(window.onto(Opens::Ready, false, at(0)) == Opens::Waits);
        assert_eq!(window.waits(at(2_000)), Some(Duration::from_secs(3)));
        assert_eq!(window.waits(at(5_000)), None);
        // Known by then, it waits no more.
        window.now(Opens::Ready, true, false);
        assert_eq!(window.waits(at(2_000)), None);
    }
}
