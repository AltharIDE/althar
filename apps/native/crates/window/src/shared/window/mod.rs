//! The renderer's `shared/window` (its `.ts` files that are the window's own logic): the system's accent kept legible,
//! what made a frame slow, the window's language and scheme, and what a place shows while it is read.

pub mod accent;
pub mod evenness;
pub mod frames;
pub mod language;
pub mod pending;
#[cfg(feature = "views")]
pub mod pending_view;
pub mod preferences;
#[cfg(feature = "views")]
pub mod read_failed;
pub mod scheme;
pub mod update;
