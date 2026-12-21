//! The kit's home area, `packages/ui/src/home`: Home's parts. It stands on `althar-kit` alone: areas never import
//! each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

mod chat_list;
#[cfg(feature = "wip-need")]
mod edge_sheet;
#[cfg(test)]
mod harness;
mod ideas;
#[cfg(feature = "wip-need")]
mod island;
mod need_line;
mod other_workspaces;
mod project_list;
mod project_word;
mod since_row;
mod work_ticks;

pub use chat_list::*;
#[cfg(feature = "wip-need")]
pub use edge_sheet::*;
pub use ideas::*;
#[cfg(feature = "wip-need")]
pub use island::*;
pub use need_line::*;
pub use other_workspaces::*;
pub use project_list::*;
pub use project_word::*;
pub use since_row::*;
pub use work_ticks::*;
