//! When a window opens under Althar's light and mark ([`Launch`](althar_kit_screens::Launch)), as the web's page does
//! (apps/desktop/src/renderer/main.tsx): once, onto the first it has to show.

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
    /// This computer's couldn't open before: tried again, as the web's page is loaded again, the mark is there a moment.
    again: bool,
}

impl Opening {
    pub fn of_a_window() -> Opening {
        Opening::new(launches())
    }

    fn new(plays: bool) -> Opening {
        Opening {
            plays,
            reached: false,
            again: false,
        }
    }

    /// Whether it plays now, and what: `ready` to open, and at once (`quick`) where there is something to come back to.
    /// A page that says why nothing opens, or how a workspace elsewhere does, has nothing over it: what opens after is
    /// opened onto then.
    pub fn now(&mut self, opens: Opens, here: bool, comes_back: bool) -> Option<(bool, bool)> {
        if opens == Opens::Says {
            // What was opened onto and went is no opening when it is back.
            self.plays &= !self.reached;
            self.again |= here;
            return None;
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
}
