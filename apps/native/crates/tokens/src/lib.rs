//! Althar's design tokens for the native app: the kit's own (packages/ui/src/styles), so a window drawn with GPUI
//! looks and moves as the web one does. `generated.rs` is written from the kit's CSS by
//! `bun apps/native/scripts/tokens.ts`; nothing in it is copied by hand.
//!
//! What differs between the themes is a field of [`Theme`], read from [`Theme::LIGHT`] or [`Theme::DARK`]; what is
//! the same in both is a constant ([`R`], [`FAST`], [`EASE_MOVE`], …). Every custom property the kit declares lands
//! in one or the other, or in [`RAW`] with its text where it has no type here, and [`DECLARED`] lists them all, so
//! [`Theme::get`] finds any of them by its CSS name.

mod colour;
mod easing;
#[rustfmt::skip]
mod generated;
pub mod motion;
mod values;

pub use colour::Rgba;
pub use easing::{CubicBezier, Easing, LinearPoint};
pub use generated::*;
pub use values::{
    Clamp, Declared, Filter, Gradient, GradientStop, Kind, Raw, Scheme, Shadow, Source, Value,
};
