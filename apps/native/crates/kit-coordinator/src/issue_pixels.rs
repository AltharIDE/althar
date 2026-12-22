//! `coordinator/Issue`'s field of squares (`Pixels.tsx`): small squares in the card's ink, each fading in and out on
//! its own beat, behind the right of the card and thinning out before it reaches the text (the module's mask). It
//! holds one still frame until the card is pointed at or focused, and always under reduced motion; while it plays it
//! is drawn anew at a low frame rate.
//!
//! The web draws each square's beat from `Math.random`, so each page's field differs; this one is from Mulberry32,
//! seeded as the suite seeds the web's own `Math.random` when it exports the stories.

use std::time::Duration;

use althar_kit::{
    clock,
    css::{El, Module, el},
    motion::reduced_motion,
};
use gpui_kit::{
    App, Bounds, ElementId, FocusHandle, Hsla, Pixels as Px, Styled as _, Window, canvas, fill,
    point, px, size,
};

static STYLES: Module = Module::new("coordinator/Issue/Pixels.module.css");
static ISSUE: Module = Module::new("coordinator/Issue/Issue.module.css");

/// A square's side and the gap between two, in px, and the frames a second it plays at.
const CELL: f32 = 5.;
const GAP: f32 = 2.;
const FPS: f64 = 18.;
/// Where its own time starts, in ms.
const FIRST: f64 = 2400.;

/// The field of one card.
pub(crate) struct Pixels {
    id: ElementId,
    /// The card's focus, where it can be focused and so pointed at: without it, it never plays.
    link: Option<FocusHandle>,
}

#[derive(Clone, Copy)]
struct Cell {
    speed: f64,
    phase: f64,
    peak: f64,
}

/// The first `count` cells of the field: each its own speed and phase; about a third dormant, so it breathes in
/// patches.
fn cells(count: usize) -> Vec<Cell> {
    let mut state: u32 = 0x9e37_79b9;
    let mut random = move || {
        state = state.wrapping_add(0x6d2b_79f5);
        let t = (state ^ (state >> 15)).wrapping_mul(1 | state);
        let t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.
    };
    (0..count)
        .map(|_| Cell {
            speed: 0.4 + random() * 1.3,
            phase: random() * std::f64::consts::TAU,
            peak: if random() < 0.34 {
                0.05
            } else {
                0.18 + random() * 0.5
            },
        })
        .collect()
}

/// How much of a square shows at time `at` (ms).
fn alpha(cell: Cell, at: f64) -> f64 {
    cell.peak * (0.5 + 0.5 * (at * 0.001 * cell.speed + cell.phase).sin()).powi(3)
}

/// The mask: `transparent 30%, rgba(0,0,0,.5) 62%, #000 100%`, at `across` of the card's width.
fn mask(across: f32) -> f32 {
    match across {
        x if x <= 0.3 => 0.,
        x if x <= 0.62 => (x - 0.3) / 0.32 * 0.5,
        x => (0.5 + (x - 0.62) / 0.38 * 0.5).min(1.),
    }
}

/// The field's own time, which runs only while it plays, so it picks up where it stopped.
struct Clock {
    at: f64,
    last: Option<jiff::Timestamp>,
}

impl Pixels {
    pub(crate) fn new(id: impl Into<ElementId>, link: Option<FocusHandle>) -> Pixels {
        Pixels {
            id: id.into(),
            link,
        }
    }

    pub(crate) fn el(self) -> El {
        let Pixels { id, link } = self;
        el(&STYLES, "pixels")
            .class(&ISSUE, "pixels")
            .tag("canvas")
            .attr("aria-hidden", "true")
            .element(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| paint(&id, link.as_ref(), bounds, window, cx),
                )
                .size_full(),
            )
    }
}

fn paint(
    id: &ElementId,
    link: Option<&FocusHandle>,
    bounds: Bounds<Px>,
    window: &mut Window,
    cx: &mut App,
) {
    let kept = window.use_keyed_state((id.clone(), "clock"), cx, |_, _| Clock {
        at: FIRST,
        last: None,
    });
    let live = link
        .is_some_and(|focus| focus.is_focused(window) || bounds.contains(&window.mouse_position()))
        && !reduced_motion(cx);
    let at = if live {
        let now = clock::now();
        let frame = Duration::from_secs_f64(1. / FPS);
        let at = kept.update(cx, |clock, _| {
            // The first beat draws at once.
            let passed = clock.last.map_or(frame.as_secs_f64(), |last| {
                now.duration_since(last).as_secs_f64().max(0.)
            });
            if passed >= frame.as_secs_f64() {
                clock.at += passed * 1000.;
                clock.last = Some(now);
            }
            clock.at
        });
        window.request_animation_frame();
        at
    } else {
        kept.update(cx, |clock, _| {
            clock.last = None;
            clock.at
        })
    };

    let ink: Hsla = window.text_style().color;
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let step = CELL + GAP;
    let (cols, rows) = (
        (width / step).ceil() as usize,
        (height / step).ceil() as usize,
    );
    for (index, cell) in cells(cols * rows).into_iter().enumerate() {
        let shown = alpha(cell, at);
        if shown < 0.015 {
            continue;
        }
        let (x, y) = ((index % cols) as f32 * step, (index / cols) as f32 * step);
        let shown = shown as f32 * mask((x + CELL / 2.) / width);
        if shown <= 0. {
            continue;
        }
        let square = Bounds::new(
            bounds.origin + point(px(x), px(y)),
            size(px(CELL), px(CELL)),
        );
        window.paint_quad(fill(square.intersect(&bounds), ink.opacity(shown)));
    }
}

#[cfg(test)]
mod tests {
    use super::{Cell, alpha, mask};

    #[test]
    fn thins_out_toward_the_words() {
        assert_eq!(mask(0.1), 0.);
        assert_eq!(mask(0.62), 0.5);
        assert_eq!(mask(1.), 1.);
    }

    #[test]
    fn breathes_up_to_its_peak() {
        let cell = Cell {
            speed: 1.,
            phase: std::f64::consts::FRAC_PI_2,
            peak: 0.5,
        };
        assert!((alpha(cell, 0.) - 0.5).abs() < 1e-9);
    }
}
