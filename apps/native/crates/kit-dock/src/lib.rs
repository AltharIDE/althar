//! The kit's dock area, `packages/ui/src/dock`: the dock beside a task. It stands on `althar-kit` alone: areas
//! never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how it is made from it and shown to match.

mod accept_peek;
mod call_peek;
mod dock;
mod list_peek;
mod work_peek;

pub use accept_peek::*;
pub use call_peek::*;
pub use dock::*;
pub use list_peek::*;
pub use work_peek::*;
