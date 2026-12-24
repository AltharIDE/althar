//! Althar's design tokens for the native app: the kit's own (packages/ui/src/styles), so a window drawn with GPUI
//! looks and moves as the web one does. `generated.rs` is written from the kit's CSS by
//! `bun apps/native/scripts/tokens.ts`; nothing in it is copied by hand, and tests/chromium.json, what Chromium
//! computes and paints for every token (`bun apps/native/scripts/tokensGolden.ts`), holds it to the browser.
//!
//! What differs between the themes is a field of [`Theme`], read from [`Theme::light`] or [`Theme::dark`]; what is
//! the same in both is a constant ([`R`], [`FAST`], [`EASE_MOVE`], …). A part that only night sets is read through
//! its method ([`Theme::kbd_ink`]), which falls back to its light look as the kit's `var(--part, …)` does, so a theme
//! whose tokens are set again for what a sheet holds reads its parts as CSS would. Every custom property the kit
//! declares lands in one or another, and [`DECLARED`] lists them all, so [`Theme::get`] finds any of them by its CSS
//! name.

mod colour;
mod easing;
pub mod oklab;
#[rustfmt::skip]
mod generated;
pub mod motion;
mod values;

pub use colour::Rgba;
pub use easing::{CubicBezier, Easing, LinearPoint};
pub use generated::*;
pub use values::{
    Clamp, Declared, Filter, Gradient, GradientStop, Kind, Part, Scheme, Shadow, Source, Value,
};
