//! The kit's coordinator area, `packages/ui/src/coordinator`: the coordinator's own parts. It stands on `althar-
//! kit` alone: areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

mod aside_card;

pub use aside_card::*;
mod task_ask;
pub use task_ask::*;
mod setting_change;
pub use setting_change::*;
mod issue;
mod task_card;
pub use issue::*;
pub use task_card::*;
mod issue_changes;
pub use issue_changes::*;
mod issue_draft;
pub use issue_draft::*;
mod team_dialog;
pub use team_dialog::*;
