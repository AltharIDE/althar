//! What a screen is made of arriving (`screens/Launch`'s `arrive`): each piece from a little below its place, on a
//! spring and out of nothing, later the further down and across it sits. The window opens so, and so does the first call
//! that comes to a home at rest.
//!
//! The web finds the pieces on the page (`data-arrive`, `data-arrive-each`); here who draws them says each one
//! ([`Arrives::piece`]) and what they are in ([`Arrives::within`]). Where a piece sits is known once it has been laid
//! out, and by then it is hidden still: the first starts after [`START`]. With less motion nothing moves, and nothing is
//! hidden.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use althar_tokens::{
    self as tokens,
    motion::{SpringEasing, spring_easing},
};
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, Global, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, SharedString, Styled, Window, WindowId, point, px,
};

use super::{Timing, Transform, moved};
use crate::observe::gliding;

/// When the first starts, and how much later one does at the foot of what they are in, and at its far side, in ms
/// (`timeline.ts`' `AT.open.arrive`).
const START: f32 = 140.;
const DOWN: f32 = 320.;
const ACROSS: f32 = 120.;
/// How far below its place it starts, in px, and how small.
const RISE: f32 = 24.;
const SCALE: f32 = 0.985;
const FADE: Timing = Timing {
    duration: Duration::from_millis(340),
    easing: tokens::Easing::CubicBezier(tokens::CubicBezier::new(0.33, 1., 0.68, 1.)),
};

/// When a piece starts, by where it sits in what it is in.
fn delay_of(piece: Bounds<Pixels>, within: Bounds<Pixels>) -> Duration {
    let share = |at: Pixels, long: Pixels| (at / long).clamp(0., 1.);
    let ms = START
        + share(piece.top() - within.top(), within.size.height) * DOWN
        + share(piece.left() - within.left(), within.size.width) * ACROSS;
    Duration::from_millis(ms.round() as u64)
}

/// How a piece is drawn `elapsed` after they began to arrive, starting after `delay`.
fn arriving(elapsed: Duration, delay: Duration, spring: &SpringEasing) -> Transform {
    let since = elapsed.saturating_sub(delay);
    let settled = match since >= spring.duration {
        true => 1.,
        false => spring.sample(since.as_secs_f32() / spring.duration.as_secs_f32()),
    };
    let from = Transform {
        dy: RISE,
        scale: SCALE,
        ..Transform::NONE
    };
    Transform {
        opacity: FADE.after(delay, elapsed),
        ..from.mix(&Transform::NONE, settled)
    }
}

fn spring() -> SpringEasing {
    spring_easing(0.62, 0.8, 48)
}

type Within = Rc<Cell<Option<Bounds<Pixels>>>>;
type Delays = Rc<RefCell<HashMap<SharedString, Duration>>>;

#[derive(Clone)]
struct Coming {
    began: Instant,
    spring: Rc<SpringEasing>,
    within: Within,
    delays: Delays,
}

#[derive(Default)]
struct Kept {
    coming: Option<Coming>,
    /// The opening of the window they last arrived in.
    opened: Option<Instant>,
}

/// The windows opening onto what they show, and since when ([`opens`]).
#[derive(Default)]
struct Openings(HashMap<WindowId, Instant>);

impl Global for Openings {}

/// How long after its window opened something drawn may still take part.
const OPENING: Duration = Duration::from_millis(100);

/// The window opens onto what it shows now, whose pieces arrive (screens/Launch).
pub fn opens(window: &Window, cx: &mut App) {
    let now = cx.background_executor().now();
    let id = window.window_handle().window_id();
    cx.default_global::<Openings>().0.insert(id, now);
}

/// This frame's arrivals: none where nothing arrives.
#[derive(Clone)]
pub struct Arrives {
    now: Instant,
    coming: Option<Coming>,
}

/// The pieces of `id`, which begin to arrive in the frame that says they `come`, or as their window opens.
pub fn arrives(id: impl Into<ElementId>, come: bool, window: &mut Window, cx: &mut App) -> Arrives {
    let now = cx.background_executor().now();
    let reduced = cx.reduce_motion();
    let kept = window.use_keyed_state(id.into(), cx, |_, _| Kept::default());
    let opening = (cx.try_global::<Openings>())
        .and_then(|all| all.0.get(&window.window_handle().window_id()).copied())
        .filter(|at| now.saturating_duration_since(*at) < OPENING);
    let coming = kept.update(cx, |kept, _| {
        let opens = opening.is_some() && kept.opened != opening;
        if opens {
            kept.opened = opening;
        }
        if (come || opens) && !reduced {
            kept.coming = Some(Coming {
                began: opening.filter(|_| opens).unwrap_or(now),
                spring: Rc::new(spring()),
                within: Rc::default(),
                delays: Rc::default(),
            });
        }
        // Over once the last there could be has settled.
        let last = Duration::from_millis((START + DOWN + ACROSS) as u64);
        (kept.coming).take_if(|one| {
            reduced || now.saturating_duration_since(one.began) >= last + one.spring.duration
        });
        kept.coming.clone()
    });
    if coming.is_some() {
        window.request_animation_frame();
    }
    Arrives { now, coming }
}

impl Arrives {
    /// Whether anything arrives.
    pub fn any(&self) -> bool {
        self.coming.is_some()
    }

    /// What the pieces are in: where each sits in it says when it starts.
    pub fn within(&self, held: impl IntoElement) -> AnyElement {
        match &self.coming {
            None => held.into_any_element(),
            Some(coming) => {
                let within = coming.within.clone();
                seen(held, Transform::NONE, move |bounds| {
                    within.set(Some(bounds))
                })
            }
        }
    }

    /// One of the pieces, by a key of its own among them.
    pub fn piece<E: IntoElement + Styled>(
        &self,
        key: impl Into<SharedString>,
        child: E,
    ) -> AnyElement {
        let Some(coming) = &self.coming else {
            return child.into_any_element();
        };
        let key = key.into();
        let delay = coming.delays.borrow().get(&key).copied();
        let elapsed = self.now.saturating_duration_since(coming.began);
        // Hidden until where it sits is known, as until it starts.
        let drawn = match delay {
            Some(delay) => arriving(elapsed, delay, &coming.spring),
            None => arriving(Duration::ZERO, Duration::from_millis(1), &coming.spring),
        };
        let (within, delays) = (coming.within.clone(), coming.delays.clone());
        seen(moved(child, drawn), drawn, move |bounds| {
            if let Some(within) = within.get() {
                (delays.borrow_mut().entry(key.clone()))
                    .or_insert_with(|| delay_of(bounds, within));
            }
        })
    }
}

/// Says where what it holds is laid out, and is nothing else.
struct Seen {
    child: AnyElement,
    /// How what it holds moves it, for the gallery's motion capture.
    moves: Transform,
    tell: Box<dyn Fn(Bounds<Pixels>)>,
}

fn seen(
    child: impl IntoElement,
    moves: Transform,
    tell: impl Fn(Bounds<Pixels>) + 'static,
) -> AnyElement {
    Seen {
        child: child.into_any_element(),
        moves,
        tell: Box::new(tell),
    }
    .into_any_element()
}

impl Element for Seen {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.stands_here();
        (self.tell)(bounds);
        let by = point(px(self.moves.dx), px(self.moves.dy));
        gliding(by, self.moves.scale, None, || {
            self.child.prepaint(window, cx)
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::size;

    use super::*;

    fn at(x: f32, y: f32, wide: f32, high: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(wide), px(high)))
    }

    #[test]
    fn a_piece_starts_later_the_further_down_and_across_it_sits() {
        let within = at(100., 50., 400., 200.);
        let ms = |piece| delay_of(piece, within).as_millis();
        assert_eq!(ms(at(100., 50., 10., 10.)), 140);
        assert_eq!(ms(at(100., 150., 10., 10.)), 300);
        assert_eq!(ms(at(300., 150., 10., 10.)), 360);
        // Past its foot, no later than at it; one with no height is all at its top.
        assert_eq!(ms(at(100., 900., 10., 10.)), 460);
    }

    #[test]
    fn it_waits_unseen_below_its_place_then_settles_there_whole() {
        let delay = Duration::from_millis(140);
        let waiting = arriving(Duration::from_millis(100), delay, &spring());
        assert_eq!(
            (waiting.dy, waiting.scale, waiting.opacity),
            (24., 0.985, 0.)
        );
        let coming = arriving(Duration::from_millis(260), delay, &spring());
        assert!(coming.dy < 24. && coming.opacity > 0.5);
        let settled = arriving(delay + spring().duration, delay, &spring());
        assert_eq!(settled, Transform::NONE);
    }
}
