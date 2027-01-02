//! A chevron that turns where what it opens is open, as `transform: rotate()` with a `transition` turns the web's. The
//! CSS engine doesn't draw a `rotate` (crates/kit/PORTING.md), so the turn is drawn here: still, it is the icon's own
//! picture, as the web's rotated layer lands on the drawing turned; while it turns, the same drawing as GPUI's SVG,
//! rotated about its middle. It is a part, which the motion capture lists where it turned, as the web's lists the
//! element its transition moves.

use std::{cell::Cell, f32::consts::PI, rc::Rc};

use althar_kit::{
    control::eased_number_over,
    foundations::{Icon, IconName, icon::drawing},
    observe::{Looped, ObservePart as _},
    theme::{ActiveTheme, colour},
};
use althar_tokens as tokens;
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, Refineable as _, RenderOnce, StyleRefinement,
    Styled, Transformation, Window, div, px, radians, size, svg,
};

/// `<Icon name size className={s.chev} />` under a rule that turns it by `degrees` where it is open, over `--fast`.
#[derive(IntoElement)]
pub(crate) struct Turning {
    id: ElementId,
    /// The drawing at rest, and the one it lands on, turned.
    shut: IconName,
    open: IconName,
    degrees: f32,
    size: f32,
    turned: bool,
    part: &'static str,
    style: StyleRefinement,
}

impl Turning {
    /// `shut` is the icon the web draws; `open`, the icon that is `shut` turned by `degrees`.
    pub(crate) fn new(
        id: impl Into<ElementId>,
        shut: IconName,
        open: IconName,
        degrees: f32,
        size: f32,
    ) -> Turning {
        Turning {
            id: id.into(),
            shut,
            open,
            degrees,
            size,
            turned: false,
            part: "chev",
            style: StyleRefinement::default(),
        }
    }

    /// Its name as a part: the class the web's capture names it by, where that isn't `chev`.
    pub(crate) fn named(mut self, part: &'static str) -> Turning {
        self.part = part;
        self
    }

    pub(crate) fn turned(mut self, turned: bool) -> Turning {
        self.turned = turned;
        self
    }
}

impl Styled for Turning {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Turning {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let target = if self.turned { 1. } else { 0. };
        // `@media (prefers-reduced-motion: reduce)`: the kit's base stills every transition.
        let turned = match cx.reduce_motion() {
            true => target,
            false => eased_number_over(
                (self.id, "turn"),
                target,
                tokens::FAST,
                tokens::EASE,
                window,
                cx,
            ),
        };
        // How far it is turned, for the motion capture: a turn that ends, which the capture waits for. Its own
        // transform only turns it.
        let looped = Looped {
            rotate: Some(self.degrees * turned),
            scale: Some(1.),
            settles: true,
            ..Looped::default()
        };
        let mut chevron = div().flex_none().size(px(self.size));
        chevron.style().refine(&self.style);
        if turned <= 0. || turned >= 1. {
            let icon = if turned >= 1. { self.open } else { self.shut };
            return chevron
                .child(Icon::new(icon).size(self.size))
                .looping_part(self.part, looped)
                .into_any_element();
        }
        let ink = self
            .style
            .text
            .color
            .unwrap_or_else(|| colour(cx.theme().tokens.t_3));
        chevron
            .child(
                svg()
                    .flex_none()
                    .size(px(self.size))
                    .data(drawing(self.shut.file(), self.size).as_bytes())
                    .text_color(ink)
                    .with_transformation(Transformation::rotate(radians(
                        PI * self.degrees / 180. * turned,
                    ))),
            )
            .looping_part(self.part, looped)
            .into_any_element()
    }
}

/// A tab's × where the tab has a dot: `.tab:has(.yours) .close svg`, a quarter turn back and at `scale(0.4)` at rest,
/// which turns up out of the dot to `transform: none` over `--enter` while the tab is pointed at or the × has the
/// keyboard, and back over `--exit`, both on `--ease-out`. The part the web's capture names `button svg`.
#[derive(IntoElement)]
pub(crate) struct Cross {
    id: ElementId,
    shown: bool,
    /// Set where its button's own CSS shows it: a tab the pointer is on, as a story forces one.
    lit: Rc<Cell<bool>>,
}

/// How far the × is turned back, and how small it is, at rest.
const CROSS_TURN: f32 = -90.;
const CROSS_SCALE: f32 = 0.4;
/// `<IconButton size="small">`'s glyph.
const CROSS_SIZE: f32 = 11.;

impl Cross {
    pub(crate) fn new(id: impl Into<ElementId>, shown: bool) -> Cross {
        Cross {
            id: id.into(),
            shown,
            lit: Rc::default(),
        }
    }

    pub(crate) fn lit(mut self, lit: Rc<Cell<bool>>) -> Cross {
        self.lit = lit;
        self
    }
}

/// Where the × is, `shown` of the way out of the dot: its turn in degrees, and its scale.
pub(crate) fn cross_at(shown: f32) -> (f32, f32) {
    (
        CROSS_TURN * (1. - shown),
        CROSS_SCALE + (1. - CROSS_SCALE) * shown,
    )
}

impl RenderOnce for Cross {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let turned = self.shown || self.lit.get();
        let target = if turned { 1. } else { 0. };
        // `@media (prefers-reduced-motion: reduce)`: `transition: none`, so it is where it goes at once.
        let shown = match cx.reduce_motion() {
            true => target,
            false => eased_number_over(
                (self.id, "cross"),
                target,
                if turned { tokens::ENTER } else { tokens::EXIT },
                tokens::EASE_OUT,
                window,
                cx,
            ),
        };
        let (turn, scale) = cross_at(shown);
        let looped = Looped {
            rotate: Some(turn),
            scale: Some(scale),
            settles: true,
            ..Looped::default()
        };
        let glyph = div().flex_none().size(px(CROSS_SIZE));
        if shown >= 1. {
            return glyph
                .child(Icon::new(IconName::Close).size(CROSS_SIZE))
                .looping_part("button svg", looped)
                .into_any_element();
        }
        glyph
            .child(
                svg()
                    .flex_none()
                    .size(px(CROSS_SIZE))
                    .data(drawing(IconName::Close.file(), CROSS_SIZE).as_bytes())
                    .text_color(window.text_style().color)
                    .with_transformation(
                        Transformation::rotate(radians(PI * turn / 180.))
                            .with_scaling(size(scale, scale)),
                    ),
            )
            .looping_part("button svg", looped)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::cross_at;

    /// `.tab:has(.yours) .close svg`: `rotate(-90deg) scale(0.4)` at rest, `transform: none` when shown.
    #[test]
    fn the_cross_turns_up_out_of_the_dot() {
        assert_eq!(cross_at(0.), (-90., 0.4));
        assert_eq!(cross_at(1.), (0., 1.));
        let (turn, scale) = cross_at(0.5);
        assert!((turn + 45.).abs() < 1e-4 && (scale - 0.7).abs() < 1e-4);
    }
}
