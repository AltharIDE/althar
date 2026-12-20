//! Althar's kit for the native app, on gpui-base: the components of `packages/ui`, area by area, drawn as the web kit
//! draws them (docs/plans/native.md, "The kit"). Each component keeps its React counterpart's name and structure, and
//! its module the React folder's name, so the two read side by side; its stories are the gallery's
//! (`crates/gallery`).
//!
//! - [`theme`]: the tokens of the scheme the window shows, as GPUI colours (`styles/tokens.css`, `dark.css`).
//! - [`fonts`] and [`text`]: the web kit's own font files, and the type every part inherits (`styles/base.css`), set by
//!   GPUI's own text.
//! - [`motion`]: an overlay popping open and a part pressed, scaled as they're painted (`--scale-pop`,
//!   `--scale-press`).
//! - [`primitives`]: general parts (`packages/ui/src/primitives`).
//!
//! Call [`init`] once, before the first window opens.

pub mod fonts;
pub mod motion;
pub mod observe;
pub mod primitives;
pub mod text;
pub mod theme;

pub use theme::{ActiveTheme, Appearance, Theme};

/// Loads the kit's fonts and puts its theme in place, on paper: light is the default appearance (DESIGN.md).
pub fn init(cx: &mut gpui_kit::App) {
    fonts::load(cx);
    Theme::set(Appearance::Light, cx);
}
