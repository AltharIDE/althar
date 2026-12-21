//! The kit's outputs area, `packages/ui/src/outputs`: what a task made: its changes, pictures, usage. It stands on
//! `althar-kit` alone and the reading parts (`althar-kit-reads`): areas never import each other
//! (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

pub mod checks_wait;
#[cfg(test)]
mod harness;

pub use checks_wait::{CheckState, ChecksWait, ChecksWaitCheck, ChecksWaitProps};
