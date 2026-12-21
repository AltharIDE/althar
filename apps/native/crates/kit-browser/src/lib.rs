//! The kit's browser area, `packages/ui/src/browser`: the browser pane's frame and panel. It stands on `althar-kit`
//! alone: areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

#[cfg(test)]
mod harness;
#[cfg(feature = "wip-browser")]
mod page_frame;
#[cfg(feature = "wip-browser")]
mod page_panel;

#[cfg(feature = "wip-browser")]
pub use page_frame::*;
#[cfg(feature = "wip-browser")]
pub use page_panel::*;
