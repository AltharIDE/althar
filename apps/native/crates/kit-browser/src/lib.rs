//! The kit's browser area, `packages/ui/src/browser`: the browser pane's frame and panel. It stands on `althar-kit`
//! alone: areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how it is made from it and shown to match.

#[cfg(test)]
use althar_kit::harness;
mod engine_scene;
mod page_frame;
mod page_panel;

pub use engine_scene::{EngineScene, OPENS};
pub use page_frame::*;
pub use page_panel::*;
