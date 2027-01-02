//! `foundations/Logo`: Althar's own mark, the section through an architect's triangular scale ruler, bored through the
//! middle, with a point of cobalt in the bore. Drawn in the ink around it; the point is `--live`, Althar's colour.
//! Decoration, like the other marks: the name beside it is what reads.
//!
//! On a 24 grid: an equilateral triangle about the centroid (12, 14.4), faces hollowed to a 15.36 radius, tips cut
//! flat, so the section spans 4.8 to 19.2 and sits centred. The point is a touch larger than the drawing it came from,
//! so it still reads at 16px.

mod logo_paths;

use gpui_kit::{
    App, Hsla, IntoElement, ParentElement, Refineable, RenderOnce, StyleRefinement, Styled, Window,
    div, px,
};

pub use logo_paths::{LOGO_BORE, LOGO_SECTION};

use super::picture::{Picture, css};
use crate::theme::{ActiveTheme, colour};

/// What a story gives the logo, as `LogoProps` names it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogoProps {
    #[serde(default = "Logo::default_size")]
    pub size: f32,
}

/// Althar's mark, `size` px square (16 unless given), in the colour of the text around it, its point cobalt.
#[derive(IntoElement)]
pub struct Logo {
    size: f32,
    point: Option<Hsla>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Logo {
    pub fn new() -> Logo {
        Logo {
            size: Logo::default_size(),
            point: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn from_props(props: LogoProps) -> Logo {
        Logo::new().size(props.size)
    }

    fn default_size() -> f32 {
        16.
    }

    /// Its width and height, in px.
    pub fn size(mut self, size: f32) -> Logo {
        self.size = size;
        self
    }

    /// The point's colour where `--live` is set again around it (the favicon's tile keeps light cobalt in every
    /// theme); the theme's `--live` unless given.
    pub fn point(mut self, point: Hsla) -> Logo {
        self.point = Some(point);
        self
    }
}

impl Default for Logo {
    fn default() -> Logo {
        Logo::new()
    }
}

impl Styled for Logo {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Logo {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let point = self.point.unwrap_or_else(|| colour(cx.theme().tokens.live));
        let mut logo = div().flex_none().size(px(self.size));
        logo.style().refine(&self.style);
        logo.child(Picture::new(svg(self.size, point)))
    }
}

fn svg(size: f32, point: Hsla) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="{size}" height="{size}" fill="currentColor"><path d="{LOGO_SECTION}{LOGO_BORE}" fill-rule="evenodd"/><circle cx="12" cy="14.4" r="0.8" fill="{}"/></svg>"#,
        css(point)
    )
}
