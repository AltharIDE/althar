//! The kit's outputs area, `packages/ui/src/outputs`: what a task made: its changes, pictures, usage. It stands on
//! `althar-kit` alone and the reading parts (`althar-kit-reads`): areas never import each other
//! (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how it is made from it and shown to match.

mod change_set;
mod change_track;
mod change_view;
mod checks_wait;
#[cfg(test)]
use althar_kit::harness;
mod line_comments;
pub(crate) mod merge_needs;
mod no_outputs;
mod post_screenshots;
mod ship_button;
mod usage;
mod what_it_made;

pub use change_set::*;
pub use change_track::*;
pub use change_view::*;
pub use checks_wait::*;
pub use line_comments::*;
pub use merge_needs::*;
pub use no_outputs::*;
pub use post_screenshots::*;
pub use ship_button::*;
pub use usage::*;
pub use what_it_made::*;
