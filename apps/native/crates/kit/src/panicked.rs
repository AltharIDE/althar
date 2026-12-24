//! What parts being drawn keep aside for those in them (what they are given, the elements they are in, the theme) is taken
//! back as each is done, and a panic in one leaves it: what is drawn next would be drawn as if in them still.

use gpui_kit::App;

use crate::{css, primitives, text};

/// Nothing is being drawn: a window panicked as it was, and was given up ([`gpui_kit::Panicked`]).
pub fn out_of_every_part(cx: &mut App) {
    css::el::forget();
    css::sticky::forget();
    text::clamp::forget();
    text::inline::forget();
    text::selection::forget();
    primitives::overlay::forget();
    primitives::provide::forget();
    primitives::retheme::forget(cx);
}
