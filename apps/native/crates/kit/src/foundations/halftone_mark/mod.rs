//! `foundations/HalftoneMark`: Althar's mark printed as a halftone, as the launch sets it: the dots in the ink around
//! it, the point cobalt in the bore. It comes up once, the base first and the tip last, each dot growing into place,
//! then the point. With motion reduced it is simply there. Decoration, like the Logo (`aria-hidden`): what reads is the
//! words beside it.
//!
//! The web draws it on a canvas, a frame at a time; here each frame is an SVG of the same circles at the same
//! alphas, drawn as a [`Picture`].

mod halftone;

use std::{fmt::Write as _, time::Duration};

use gpui_kit::{
    Animation, AnimationExt, App, ElementId, Hsla, IntoElement, ParentElement, Refineable,
    RenderOnce, StyleRefinement, Styled, Window, div, px,
};

pub use halftone::{
    BORE, BORE_RADIUS, CORNERS, DOTS, Dot, FACE_RADIUS, POINT_RADIUS, Point, halftone, in_section,
    jitter_of,
};

use super::picture::{Picture, css};
use crate::theme::{ActiveTheme, colour};

/// How long it takes to come up, in ms: the dots, then the point (`HALFTONE_RISE`).
pub mod rise {
    /// When the last row of dots starts, after the first: the base first, the tip last.
    pub const DOTS: f64 = 620.;
    /// How much later a dot may start than its row, at most.
    pub const SPREAD: f64 = 160.;
    /// How long a dot takes to grow into place.
    pub const DOT: f64 = 420.;
    /// When the point starts, and how long it takes.
    pub const POINT_START: f64 = 820.;
    pub const POINT_LENGTH: f64 = 360.;
    /// When it has come up.
    pub const END: f64 = POINT_START + POINT_LENGTH;
}

/// The smallest dot drawn, in px on screen, so the tip's palest dots still show.
const LEAST_DOT: f64 = 0.6;

/// What a story gives the mark, as `HalftoneMarkProps` names it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HalftoneMarkProps {
    #[serde(default = "HalftoneMark::default_size")]
    pub size: f32,
    #[serde(default = "HalftoneMark::default_rise")]
    pub rise: bool,
}

/// Althar's mark as a halftone, `size` px square (136 unless given), coming up once unless told not to.
#[derive(IntoElement)]
pub struct HalftoneMark {
    id: ElementId,
    size: f32,
    rise: bool,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl HalftoneMark {
    /// `id` keeps where it is in coming up from one frame to the next.
    pub fn new(id: impl Into<ElementId>) -> HalftoneMark {
        HalftoneMark {
            id: id.into(),
            size: HalftoneMark::default_size(),
            rise: HalftoneMark::default_rise(),
            style: StyleRefinement::default(),
        }
    }

    pub fn from_props(id: impl Into<ElementId>, props: HalftoneMarkProps) -> HalftoneMark {
        HalftoneMark::new(id).size(props.size).rise(props.rise)
    }

    fn default_size() -> f32 {
        136.
    }

    fn default_rise() -> bool {
        true
    }

    /// Its side, in px.
    pub fn size(mut self, size: f32) -> HalftoneMark {
        self.size = size;
        self
    }

    /// Come up dot by dot; without it, it is drawn set.
    pub fn rise(mut self, rise: bool) -> HalftoneMark {
        self.rise = rise;
        self
    }
}

impl Styled for HalftoneMark {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for HalftoneMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        // The ink as a fill: the words' own black on paper, a softer light on dark, so the mark never glares. Drawn
        // again, risen already, in another theme, as the animation keeps its place.
        let ink = colour(theme.ink_fill);
        let live = colour(theme.live);
        let size = self.size;
        let mut mark = div().flex_none().size(px(size));
        mark.style().refine(&self.style);
        let set = Picture::new(svg(size, rise::END, ink, live));
        if !self.rise || cx.reduce_motion() {
            return mark.child(set).into_any_element();
        }
        let animation = Animation::new(Duration::from_secs_f64(rise::END / 1000.));
        mark.child(Picture::moving(svg(size, 0., ink, live)).with_animation(
            self.id,
            animation,
            move |_, done| match done >= 1. {
                true => Picture::new(svg(size, rise::END, ink, live)),
                false => {
                    crate::observe::moves_by_script();
                    Picture::moving(svg(size, f64::from(done) * rise::END, ink, live))
                }
            },
        ))
        .into_any_element()
    }
}

fn ease_out(x: f64) -> f64 {
    1. - (1. - x).powi(3)
}

/// The mark as it is `t` ms into coming up (`drawHalftone`): each dot that has started, growing from a little below its
/// place, faded in as it grows; then the point.
pub fn svg(size: f32, t: f64, ink: Hsla, live: Hsla) -> String {
    let least = LEAST_DOT / (f64::from(size) / 24.);
    let mut body = String::new();
    let _ = write!(body, r#"<g fill="{}">"#, css(ink));
    for dot in DOTS.iter() {
        let start = (1. - dot.down) * rise::DOTS + dot.jitter[0] * rise::SPREAD;
        let x = ((t - start) / rise::DOT).clamp(0., 1.);
        if x == 0. {
            continue;
        }
        let e = ease_out(x);
        let _ = write!(
            body,
            r#"<circle cx="{}" cy="{}" r="{}" fill-opacity="{e}"/>"#,
            dot.x,
            dot.y + (1. - e) * 0.6,
            dot.r.max(least) * e
        );
    }
    body.push_str("</g>");
    let p = ((t - rise::POINT_START) / rise::POINT_LENGTH).clamp(0., 1.);
    if p > 0. {
        let _ = write!(
            body,
            r#"<circle cx="{}" cy="{}" r="{}" fill="{}" fill-opacity="{p}"/>"#,
            BORE.x,
            BORE.y,
            POINT_RADIUS * ease_out(p),
            css(live)
        );
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="{size}" height="{size}">{body}</svg>"#
    )
}

#[cfg(test)]
mod tests {
    use gpui_kit::hsla;

    use super::{DOTS, HalftoneMarkProps, rise, svg};

    #[test]
    fn is_drawn_set_once_it_has_come_up() {
        let set = svg(
            136.,
            rise::END,
            hsla(0., 0., 0., 1.),
            hsla(0.6, 1., 0.5, 1.),
        );
        assert_eq!(set.matches("<circle").count(), DOTS.len() + 1);
        assert!(set.contains(r#"fill-opacity="1""#));
    }

    #[test]
    fn comes_up_from_the_base_and_the_point_last() {
        let ink = hsla(0., 0., 0., 1.);
        let live = hsla(0.6, 1., 0.5, 1.);
        assert_eq!(svg(136., 0., ink, live).matches("<circle").count(), 0);
        let early = svg(136., 300., ink, live);
        let base = DOTS.iter().filter(|dot| dot.down > 0.9).count();
        assert!(early.matches("<circle").count() >= base.min(1));
        assert!(early.matches("<circle").count() < DOTS.len());
        assert_eq!(
            svg(136., rise::POINT_START, ink, live)
                .matches("<circle")
                .count(),
            DOTS.len()
        );
    }

    #[test]
    fn reads_a_story_s_props() {
        let props: HalftoneMarkProps = serde_json::from_str(r#"{"size":48}"#).unwrap();
        assert_eq!((props.size, props.rise), (48., true));
    }
}
