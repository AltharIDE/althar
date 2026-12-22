//! An icon that turns where what it opens is open, as `transform: rotate()` with a `transition` turns the web's
//! chevrons. The CSS engine turns by quarters alone, so the turn between two is drawn here: still, it is the icon's own
//! picture, as the web's rotated layer lands on the drawing turned; while it turns, the same drawing as GPUI's SVG,
//! rotated about its middle. It is a part, which the motion capture lists where it turned, as the web's lists the
//! element its transition moves.

use std::{f32::consts::PI, time::Duration};

use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, Refineable as _, RenderOnce, StyleRefinement,
    Styled, Transformation, Window, div, px, radians, svg,
};

use althar_tokens::Easing;

use super::icon::{Icon, IconName, drawing};
use crate::{
    control::eased_number_over,
    observe::{Looped, ObservePart as _},
};

/// `<Icon name size className={s.chevron} />` under a rule that turns it where it is open. It goes in an element of
/// its module's class (`el(&STYLES, "chevron").tag("svg").styling(…)`), whose colour is its ink.
#[derive(IntoElement)]
pub struct Turning {
    id: ElementId,
    /// The drawing at rest, and the one it lands on, turned.
    shut: IconName,
    open: IconName,
    degrees: f32,
    size: f32,
    turned: bool,
    over: Duration,
    ease: Easing,
    part: &'static str,
    style: StyleRefinement,
}

impl Turning {
    /// One that points on, and down once what it opens is open: `rotate(90deg)`.
    pub fn on(id: impl Into<ElementId>, size: f32) -> Turning {
        Turning::new(id, IconName::Chevron, IconName::ChevronD, 90., size)
    }

    /// One that points down, and up once what it opens is open: `rotate(180deg)`.
    pub fn over(id: impl Into<ElementId>, size: f32) -> Turning {
        Turning::new(id, IconName::ChevronD, IconName::ChevronU, 180., size)
    }

    /// `shut` is the icon the web draws; `open`, the icon that is `shut` turned by `degrees`.
    pub fn new(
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
            over: althar_tokens::FOLD,
            ease: althar_tokens::EASE_FOLD,
            part: "chevron",
            style: StyleRefinement::default(),
        }
    }

    pub fn turned(mut self, turned: bool) -> Turning {
        self.turned = turned;
        self
    }

    /// How its module's `transition` turns it, where that isn't over `--fold` on `--ease-fold`.
    pub fn eased(mut self, over: Duration, ease: Easing) -> Turning {
        self.over = over;
        self.ease = ease;
        self
    }

    /// Its name as a part: the class the web's capture names it by, where that isn't `chevron`.
    pub fn named(mut self, part: &'static str) -> Turning {
        self.part = part;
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
            false => eased_number_over((self.id, "turn"), target, self.over, self.ease, window, cx),
        };
        // How far it is turned, for the motion capture: a turn that ends, which the capture waits for. Its own
        // transform only turns it.
        let looped = Looped {
            rotate: Some(self.degrees * turned),
            scale: Some(1.),
            settles: true,
            ..Looped::default()
        };
        let mut holder = div().flex_none().size(px(self.size));
        holder.style().refine(&self.style);
        if turned <= 0. || turned >= 1. {
            let icon = if turned >= 1. { self.open } else { self.shut };
            return holder
                .child(Icon::new(icon).size(self.size))
                .looping_part(self.part, looped)
                .into_any_element();
        }
        let ink = self
            .style
            .text
            .color
            .unwrap_or_else(|| window.text_style().color);
        holder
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
