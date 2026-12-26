//! An aside on its way to the board (`Asides.tsx`' `useFlights`): one that left Scratch by itself while open flies from its
//! pill to its card there. One the person made a task opens instead, and one cleared just goes.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use althar_kit::motion::{MOVE, Transform, moved};
use althar_kit_thread::asides::{Aside, AsideGhost};
use gpui_kit::{
    AnyElement, App, Bounds, IntoElement, ParentElement as _, Pixels, Styled as _, Window,
    anchored, deferred, div, px,
};

use crate::features::board::landing::Landing;

/// How many frames the board has to draw the card before nothing flies to it.
const WAITS: u32 = 30;
/// Over what floats on the board (`.ghost`'s `z-index: 60`).
const OVER: usize = 60;

struct Flight {
    aside: Aside,
    from: Bounds<Pixels>,
    landing: Landing,
    began: Option<Instant>,
    waited: u32,
    /// How many frames the conversation has drawn since the project last drew it.
    unseen: u32,
}

#[derive(Default)]
struct Inner {
    /// Where the pill was last drawn, and the aside it named.
    pill: Rc<Cell<Option<Bounds<Pixels>>>>,
    open: RefCell<Option<Aside>>,
    flight: RefCell<Option<Flight>>,
}

/// The project's flights: the conversation starts one, the board lands it, and the project draws it over both. Clones are
/// the same.
#[derive(Clone, Default)]
pub struct Flights(Rc<Inner>);

impl Flights {
    /// Where the pill says it is drawn.
    pub fn pill(&self) -> Rc<Cell<Option<Bounds<Pixels>>>> {
        self.0.pill.clone()
    }

    /// The aside open now, whose pill shows. The one before it flies where it `left` for the board.
    pub fn open(&self, now: Option<Aside>, left: impl FnOnce(&str) -> bool) {
        let was = self.0.open.replace(now.clone());
        let Some(was) = was.filter(|was| now.is_none_or(|now| now.id != was.id)) else {
            return;
        };
        if let Some(from) = self.0.pill.get()
            && left(&was.id)
        {
            self.0.flight.replace(Some(Flight {
                landing: Landing::on(&was.id),
                aside: was,
                from,
                began: None,
                waited: 0,
                unseen: 0,
            }));
        }
    }

    /// The card one is flying to, or has just come down on.
    pub fn landing(&self) -> Option<Landing> {
        (self.0.flight.borrow().as_ref()).map(|flight| flight.landing.clone())
    }

    /// Whether one is under way, asked as the conversation draws each frame of it: not one the project doesn't draw, as
    /// with the board put away, which would have the conversation drawn for good.
    pub fn under_way(&self) -> bool {
        let mut held = self.0.flight.borrow_mut();
        if let Some(flight) = held.as_mut() {
            flight.unseen += 1;
        }
        held.take_if(|flight| flight.unseen > WAITS);
        held.is_some()
    }

    /// What flies, over the window, where it is now.
    pub fn draw(&self, window: &mut Window, cx: &App) -> Option<AnyElement> {
        let mut held = self.0.flight.borrow_mut();
        let flight = held.as_mut()?;
        flight.unseen = 0;
        // It doesn't travel with less motion.
        if cx.reduce_motion() || flight.landing.over() {
            *held = None;
            return None;
        }
        window.request_animation_frame();
        let Some(to) = flight.landing.place() else {
            flight.waited += 1;
            if flight.waited > WAITS {
                *held = None;
            }
            return None;
        };
        let began = *flight.began.get_or_insert_with(Instant::now);
        if MOVE.done(began.elapsed()) {
            if !flight.landing.landed() {
                flight.landing.land();
            }
            return None;
        }
        let at = along(MOVE.progress(began.elapsed()), flight.from, to);
        let ghost = div()
            .w(flight.from.size.width)
            .h(flight.from.size.height)
            .child(AsideGhost::new(flight.aside.clone()));
        Some(
            deferred(
                anchored()
                    .position(flight.from.origin)
                    .child(moved(ghost, at)),
            )
            .with_priority(OVER)
            .into_any_element(),
        )
    }
}

/// Where it is `progress` of the way from its pill to its card's top, rising over the middle.
fn along(progress: f32, from: Bounds<Pixels>, to: Bounds<Pixels>) -> Transform {
    let middle = |at: Pixels, long: Pixels| f32::from(at + long / 2.);
    let dx = middle(to.left(), to.size.width.min(px(200.))) - middle(from.left(), from.size.width);
    let dy = middle(to.top(), to.size.height.min(px(40.))) - middle(from.top(), from.size.height);
    let over = Transform {
        dx: dx * 0.5,
        dy: dy * 0.5 - 50.,
        scale: 1.05,
        opacity: 1.,
    };
    let end = Transform {
        dx,
        dy,
        scale: 0.9,
        opacity: 0.4,
    };
    match progress {
        early if early < 0.5 => Transform::NONE.mix(&over, early * 2.),
        late => over.mix(&end, late * 2. - 1.),
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, size};

    use super::*;

    fn at(x: f32, y: f32, wide: f32, high: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(wide), px(high)))
    }

    #[test]
    fn it_rises_over_the_middle_and_comes_down_on_its_cards_top_smaller_and_fading() {
        let (from, to) = (at(12., 100., 200., 30.), at(600., 300., 240., 180.));
        assert_eq!(along(0., from, to), Transform::NONE);
        let over = along(0.5, from, to);
        assert_eq!((over.dx, over.dy, over.scale), (294., 52.5, 1.05));
        // The middle of the first 200px of the card, and of the first 40.
        let end = along(1., from, to);
        assert_eq!((end.dx, end.dy), (588., 205.));
        assert!((end.scale - 0.9).abs() < 1e-4 && (end.opacity - 0.4).abs() < 1e-4);
    }

    fn aside(id: &str) -> Aside {
        Aside {
            id: id.to_owned().into(),
            title: "Why is it slow?".into(),
            ..Aside::default()
        }
    }

    #[test]
    fn only_one_that_left_for_the_board_flies_from_where_its_pill_was() {
        let flights = Flights::default();
        flights.pill().set(Some(at(12., 100., 200., 30.)));
        flights.open(Some(aside("a")), |_| true);
        assert!(flights.landing().is_none());
        // Gone back from, or cleared.
        flights.open(None, |_| false);
        assert!(flights.landing().is_none());
        flights.open(Some(aside("a")), |_| true);
        flights.open(Some(aside("a")), |_| true);
        assert!(flights.landing().is_none());
        flights.open(None, |id| id == "a");
        assert!(flights.landing().is_some_and(|landing| landing.is("a")));
    }

    #[test]
    fn one_nobody_draws_is_over_and_asks_for_no_more_frames() {
        let flights = Flights::default();
        flights.pill().set(Some(at(12., 100., 200., 30.)));
        flights.open(Some(aside("a")), |_| true);
        flights.open(None, |_| true);
        let frames = (0..200).take_while(|_| flights.under_way()).count();
        assert_eq!(frames, WAITS as usize);
        assert!(flights.landing().is_none());
    }
}
