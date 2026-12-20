//! The look the placeholder views share, from the kit's tokens (althar-tokens): the page and its ink on paper, the type
//! every part inherits from the kit's root, and the few sizes the placeholders lay out with until the kit's components
//! take their place.

use althar_tokens::{self as tokens, Theme};
use gpui_kit::{Hsla, Pixels, Rgba, px};

/// The theme the window shows: on paper, the default appearance (DESIGN.md).
pub fn theme() -> &'static Theme {
    Theme::light()
}

/// A token's colour, as GPUI paints it.
pub fn colour(colour: tokens::Rgba) -> Hsla {
    Rgba {
        r: colour.r,
        g: colour.g,
        b: colour.b,
        a: colour.a,
    }
    .into()
}

/// The words' size and line, as the kit's root sets them.
pub fn text() -> Pixels {
    px(tokens::root::FONT_SIZE)
}

pub fn line() -> Pixels {
    px(tokens::root::FONT_SIZE * tokens::root::LINE_HEIGHT)
}

/// A conversation's words, as the kit's prose sets them.
pub fn prose() -> Pixels {
    px(tokens::PROSE_SIZE)
}

pub fn prose_line() -> Pixels {
    px(tokens::PROSE_SIZE * tokens::PROSE_LH)
}

/// A screen's title.
pub fn lede() -> Pixels {
    px(tokens::LEDE_SIZE)
}

/// The placeholders' room: between rows, around a screen's edge, and the bar's height.
pub const GAP: f32 = 8.0;
pub const EDGE: f32 = 16.0;
pub const BAR: f32 = 36.0;
/// The longest a conversation's words run, as the kit's measure sets it.
pub fn measure() -> Pixels {
    px(tokens::MEASURE)
}
