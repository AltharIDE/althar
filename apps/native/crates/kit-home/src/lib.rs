//! The kit's home area, `packages/ui/src/home`: Home's parts. It stands on `althar-kit` alone: areas never import
//! each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

mod chat_list;
mod edge_sheet;
#[cfg(test)]
mod harness;
mod ideas;
mod island;
mod need_line;
pub mod other_workspaces;
mod project_list;
mod project_word;
mod since_row;
mod work_ticks;

pub use chat_list::*;
pub use edge_sheet::*;
#[cfg(feature = "test-hooks")]
pub use ideas::always_draw;
pub use ideas::*;
pub use island::*;
pub use need_line::*;
pub use other_workspaces::*;
pub use project_list::*;
pub use project_word::*;
pub use since_row::*;
pub use work_ticks::*;
