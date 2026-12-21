//! The kit's coordinator area, `packages/ui/src/coordinator`: the coordinator's own parts. It stands on `althar-
//! kit` alone: areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

pub mod task_card;

pub use task_card::{TaskCard, TaskCardProps};
