//! The kit's outputs area, `packages/ui/src/outputs`: what a task made: its changes, pictures, usage. It stands on
//! `althar-kit` alone and the reading parts (`althar-kit-reads`): areas never import each other
//! (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

// Each behind its porter's switch while it is written (Cargo.toml's `wip-*`); the switches come off once it compiles.
#[cfg(feature = "wip-change-set")]
pub mod change_set;
#[cfg(feature = "wip-view")]
pub mod change_view;
#[cfg(feature = "wip-ship")]
pub mod checks_wait;
#[cfg(feature = "wip-view")]
pub mod line_comments;
#[cfg(feature = "wip-ship")]
pub mod no_outputs;
#[cfg(feature = "wip-ship")]
pub mod post_screenshots;
#[cfg(feature = "wip-ship")]
pub mod ship_button;
#[cfg(feature = "wip-ship")]
pub mod usage;
#[cfg(feature = "wip-view")]
pub mod what_it_made;
