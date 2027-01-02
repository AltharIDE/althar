//! `primitives/CountdownRing`: a wait as a ring that empties.

use std::time::Duration;

use gpui_kit::{App, ElementId, IntoElement, RenderOnce, StyleRefinement, Styled, Window, canvas};

use crate::{
    ActiveTheme,
    control::{LINEAR, eased_number_over},
    css::{El, Module, el},
    primitives::ring,
    theme::colour,
};

static STYLES: Module = Module::new("primitives/CountdownRing/CountdownRing.module.css");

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

/// A number as JavaScript writes it, as React sets a unitless style to it: `0`, `40.840704496667314`, `NaN`.
fn js_number(number: f64) -> String {
    if number.is_nan() {
        return "NaN".into();
    }
    if number == number.trunc() && number.abs() < 1e21 {
        return format!("{}", number as i64);
    }
    format!("{number}")
}

impl RenderOnce for CountdownRing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let left = if self.left.is_nan() {
            0.
        } else {
            self.left.clamp(0., 1.)
        };
        // What the web's circle says inline: its round, and how much of it is past (`NaN` for no share at all).
        let round = 2. * std::f64::consts::PI * f64::from(RADIUS);
        let share = f64::from(self.left).clamp(0., 1.);
        let left = eased_number_over((self.id.clone(), "left"), left, MOVE, LINEAR, window, cx);
        let (track, ink) = (colour(theme.n_4), colour(theme.t_2));
        // `<svg class="ring" viewBox="0 0 16 16" width="16" height="16" aria-hidden focusable="false">` and its two
        // circles. The engine draws no SVG stroke, nor the ring's `rotate(-90deg)`: the arcs are drawn here, from
        // twelve o'clock, in the module's inks.
        el(&STYLES, "ring")
            .tag("svg")
            .attr("aria-hidden", "true")
            .attr("focusable", "false")
            .style("width", format!("{SIDE}px"))
            .style("height", format!("{SIDE}px"))
            .style("position", "relative")
            .refine(&self.style)
            .child(El::new().tag("circle").class(&STYLES, "track"))
            .child(
                El::new()
                    .tag("circle")
                    .class(&STYLES, "left")
                    .style("stroke-dasharray", js_number(round))
                    .style("stroke-dashoffset", js_number(round * (1. - share))),
            )
            .element(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let unit = f32::from(bounds.size.width) / SIDE;
                        let centre = ring::middle(bounds, window);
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

#[cfg(test)]
mod numbers {
    /// The circle's inline numbers, as React writes a unitless style: as JavaScript prints the number.
    #[test]
    fn numbers_are_written_as_javascript_writes_them() {
        assert_eq!(super::js_number(0.), "0");
        assert_eq!(
            super::js_number(2. * std::f64::consts::PI * 6.5),
            "40.840704496667314"
        );
        assert_eq!(super::js_number(f64::NAN), "NaN");
    }
}
