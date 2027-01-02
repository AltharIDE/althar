//! One page of a dialog becoming another as a morph, as Connect a workspace's do (`Connect.module.css`' view
//! transition): the box takes its new height on the move spring, what changes words goes and then comes, the drawing's
//! cards cross over, and under them the old page leaves quickly and the new one arrives once the box has mostly moved.
//!
//! The web takes pictures of the page before. Here what turns is drawn again, still, from what it was, under what it
//! becomes, by whoever draws each: [`crate::primitives::Dialog::turning`] its title and buttons, the consumer its page,
//! whose height [`super::size_motion`] glides. All of them read how far the turn is from the one [`PageTurn`].

use std::time::Duration;

use althar_tokens as tokens;

use super::{MOVE, Timing, mix};

const fn out(ms: u64) -> Timing {
    Timing {
        duration: Duration::from_millis(ms),
        easing: tokens::EASE_OUT,
    }
}

/// How far a new page rises as it arrives.
const PAGE_RISE: f32 = 6.;

/// How far one page is into becoming the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageTurn {
    elapsed: Duration,
}

impl PageTurn {
    /// `elapsed` after the press; none once it has settled.
    pub fn at(elapsed: Duration) -> Option<PageTurn> {
        (!MOVE.done(elapsed)).then_some(PageTurn { elapsed })
    }

    /// How long after the press it is.
    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// Between where the box was and where it goes.
    pub fn moves(&self, from: f32, to: f32) -> f32 {
        mix(from, to, MOVE.progress(self.elapsed))
    }

    /// How much shows of words that change: those before, which go first, and those after.
    pub fn words(&self) -> (f32, f32) {
        let coming = out(200).after(Duration::from_millis(80), self.elapsed);
        (1. - out(100).progress(self.elapsed), coming)
    }

    /// How much shows of a card over the one it was, which stays solid under it.
    pub fn over(&self) -> f32 {
        let over = Timing {
            duration: Duration::from_millis(240),
            easing: tokens::EASE_MOVE,
        };
        over.progress(self.elapsed).clamp(0., 1.)
    }

    /// How much shows of the page before.
    pub fn page_out(&self) -> f32 {
        1. - out(120).progress(self.elapsed)
    }

    /// How much shows of the new page, and how far under its place it is.
    pub fn page_in(&self) -> (f32, f32) {
        let come = out(260).after(Duration::from_millis(110), self.elapsed);
        (come, mix(PAGE_RISE, 0., come))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> PageTurn {
        PageTurn::at(Duration::from_millis(ms)).expect("turning")
    }

    #[test]
    fn starts_as_the_page_before_and_ends_as_the_new_one() {
        let start = at(0);
        assert_eq!(start.words(), (1., 0.));
        assert_eq!(start.over(), 0.);
        assert_eq!(start.page_out(), 1.);
        assert_eq!(start.page_in(), (0., PAGE_RISE));
        assert_eq!(start.moves(10., 20.), 10.);
        let end = at(400);
        assert_eq!(end.words(), (0., 1.));
        assert_eq!(end.over(), 1.);
        assert_eq!(end.page_in(), (1., 0.));
        assert_eq!(PageTurn::at(MOVE.duration), None);
    }

    #[test]
    fn the_old_page_has_all_but_gone_before_the_new_one_comes() {
        assert_eq!(at(105).page_in().0, 0.);
        assert!(at(105).page_out() < 0.05);
        assert_eq!(at(79).words().1, 0.);
    }
}
