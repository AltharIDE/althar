//! The kit's coordinator area, `packages/ui/src/coordinator`: the coordinator's own parts. It stands on `althar-
//! kit` alone: areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

pub mod issue;
pub mod task_launch;

#[cfg(feature = "wip-cards")]
pub mod aside_card;
#[cfg(feature = "wip-automation-card")]
pub mod automation_card;
#[cfg(feature = "wip-issue")]
pub mod issue_changes;
#[cfg(feature = "wip-issue-draft")]
pub mod issue_draft;
#[cfg(feature = "wip-offers")]
pub mod preset_offer;
#[cfg(feature = "wip-offers")]
pub mod setting_change;
#[cfg(feature = "wip-cards")]
pub mod task_ask;
#[cfg(feature = "wip-cards")]
pub mod task_card;
#[cfg(feature = "wip-offers")]
pub mod team_dialog;
