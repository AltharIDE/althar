//! The kit's composer area, `packages/ui/src/composer`: what the person writes and sends, and what sits around it.
//! It stands on `althar-kit` alone: areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how it is made from it and shown to match.

pub mod behind;
pub mod commands;
pub mod comments;
pub mod composer;
pub mod context_ring;
pub mod dictation_pill;
pub mod dictation_tray;
pub mod goal;
pub mod merging_pill;
pub mod model_browser;
pub mod model_pick;
pub mod picked_words;
pub mod place_pick;
pub mod running;

#[cfg(test)]
mod harness;
