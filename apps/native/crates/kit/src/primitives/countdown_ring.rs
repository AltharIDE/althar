//! `primitives/CountdownRing`: a wait as a ring that empties.

use std::time::Duration;

use gpui_kit::{
    App, ElementId, IntoElement, ParentElement, Refineable, RenderOnce, StyleRefinement, Styled,
    Window, canvas, div, px,
};

use crate::{
    ActiveTheme,
    control::{LINEAR, eased_number_over},
    primitives::ring,
    theme::colour,
};

/// The ring's box, its circle's radius and its stroke, in px (`viewBox="0 0 16 16"`, `r="6.5"`, `stroke-width: 2`).
const SIDE: f32 = 16.;
const RADIUS: f32 = 6.5;
const STROKE: f32 = 2.;
/// `transition: stroke-dashoffset 1s linear`: from one share to the next over a second.
const MOVE: Duration = Duration::from_secs(1);

/// A wait as a ring that empties from twelve o'clock: a plan's time before it starts on its own. Decoration only (the
/// web's `aria-hidden`): the words beside it carry the time. It moves from one share to the next over a second, and
/// jumps there with reduced motion.
#[derive(IntoElement)]
pub struct CountdownRing {
    id: ElementId,
    left: f32,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl CountdownRing {
    /// How much of the wait is `left`, from 1 (all of it) to 0 (none); out of range, it holds at full or empty.
    pub fn new(id: impl Into<ElementId>, left: f32) -> CountdownRing {
        CountdownRing {
            id: id.into(),
            left,
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for CountdownRing {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CountdownRing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let left = if self.left.is_nan() {
            0.
        } else {
            self.left.clamp(0., 1.)
        };
        let left = eased_number_over((self.id.clone(), "left"), left, MOVE, LINEAR, window, cx);
        let (track, ink) = (colour(theme.n_4), colour(theme.t_2));
        let mut ring = div().relative().flex_none().size(px(SIDE));
        ring.style().refine(&self.style);
        ring.child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let unit = f32::from(bounds.size.width) / SIDE;
                    let centre = bounds.center();
                    ring::arc(
                        centre,
                        RADIUS * unit,
                        STROKE * unit,
                        1.,
                        false,
                        track,
                        window,
                    );
                    ring::arc(
                        centre,
                        RADIUS * unit,
                        STROKE * unit,
                        left,
                        true,
                        ink,
                        window,
                    );
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}
