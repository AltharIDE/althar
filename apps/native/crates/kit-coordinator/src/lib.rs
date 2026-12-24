//! The kit's coordinator area, `packages/ui/src/coordinator`: the coordinator's own parts. It stands on `althar-
//! kit` alone: areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how it is made from it and shown to match.

mod aside_card;
mod automation_card;
mod issue;
mod issue_changes;
mod issue_draft;
mod issue_glyphs;
mod issue_pixels;
mod preset_offer;
mod setting_change;
mod task_ask;
mod task_card;
mod task_launch;
mod team_dialog;

pub use aside_card::*;
pub use automation_card::*;
pub use issue::*;
pub use issue_changes::*;
pub use issue_draft::*;
pub use issue_glyphs::*;
pub use preset_offer::*;
pub use setting_change::*;
pub use task_ask::*;
pub use task_card::*;
pub use task_launch::*;
pub use team_dialog::*;
