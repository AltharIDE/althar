//! The kit's home area, `packages/ui/src/home`: Home's parts. It stands on `althar-kit` alone: areas never import
//! each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

#[cfg(test)]
mod harness;
#[cfg(feature = "wip-need")]
mod project_word;
#[cfg(feature = "wip-need")]
mod need_line;
#[cfg(feature = "wip-need")]
mod island;
#[cfg(feature = "wip-need")]
mod edge_sheet;
#[cfg(feature = "wip-need")]
mod since_row;
#[cfg(feature = "wip-lists")]
mod work_ticks;
#[cfg(feature = "wip-lists")]
mod chat_list;
#[cfg(feature = "wip-lists")]
mod ideas;
#[cfg(feature = "wip-lists")]
mod project_list;
#[cfg(feature = "wip-lists")]
mod other_workspaces;

#[cfg(feature = "wip-need")]
pub use project_word::*;
#[cfg(feature = "wip-need")]
pub use need_line::*;
#[cfg(feature = "wip-need")]
pub use island::*;
#[cfg(feature = "wip-need")]
pub use edge_sheet::*;
#[cfg(feature = "wip-need")]
pub use since_row::*;
#[cfg(feature = "wip-lists")]
pub use work_ticks::*;
#[cfg(feature = "wip-lists")]
pub use chat_list::*;
#[cfg(feature = "wip-lists")]
pub use ideas::*;
#[cfg(feature = "wip-lists")]
pub use project_list::*;
#[cfg(feature = "wip-lists")]
pub use other_workspaces::*;
