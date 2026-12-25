//! Althar's kit for the native app, on gpui-base: the components of `packages/ui`, area by area, drawn as the web kit
//! draws them (docs/plans/native.md, "The kit"). Each component keeps its React counterpart's name and structure, and
//! its module the React folder's name, so the two read side by side; its stories are the gallery's
//! (`crates/gallery`).
//!
//! - [`theme`]: the tokens of the scheme the window shows, as GPUI colours (`styles/tokens.css`, `dark.css`).
//! - [`fonts`] and [`text`]: the web kit's own font files, and the type every part inherits (`styles/base.css`), set by
//!   GPUI's own text.
//! - [`motion`]: the web kit's motion (`lib/motion`): an overlay popping open and a part pressed, scaled as they're
//!   painted (`--scale-pop`, `--scale-press`), lists that move as a whole, what arrives, goes, resizes or changes shape,
//!   and text written at a pace, each with its reduced-motion form.
//! - [`primitives`]: general parts (`packages/ui/src/primitives`).
//! - [`code`], [`files`], [`qrcodegen`] and [`dom`]: the web kit's helpers (`packages/ui/src/lib`): code coloured as
//!   Shiki colours it and read as the web reads it, what a file shows as, a QR code, and the DOM helpers that mean
//!   something to a GPUI window.
//!
//! Call [`init`] once, before the first window opens.

pub mod aria;
pub use althar_words::clock;
pub mod code;
pub mod control;
pub mod css;
pub mod dom;
pub mod editing;
pub mod engine;
pub mod files;
pub mod fonts;
pub mod forced;
pub mod foundations;
pub mod half_written;
#[cfg(any(test, feature = "test-support"))]
pub mod harness;
pub mod links;
pub mod motion;
pub mod noted;
pub mod observe;
pub mod panicked;
pub mod primitives;
pub mod qrcodegen;
pub mod seal;
pub mod slot;
pub mod spelling;
pub mod text;
pub mod theme;

pub use theme::{ActiveTheme, Appearance, Contrast, Theme, show_scrollbars};

/// Loads the kit's fonts and puts its theme in place, on paper: light is the default appearance (DESIGN.md).
pub fn init(cx: &mut gpui_kit::App) {
    fonts::load(cx);
    gpui_kit::find_words_with(text::words::word_breaks);
    Theme::set(Appearance::Light, cx);
    // Said as the app starts: keys bound have every window drawn whole, which the first menu opened would wait for.
    primitives::bind_tabs(cx);
    primitives::leave_areas(cx);
}
