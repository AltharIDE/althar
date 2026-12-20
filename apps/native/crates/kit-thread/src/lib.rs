//! The kit's thread area, `packages/ui/src/thread`: a conversation's items, turn by turn. It stands on `althar-kit`
//! alone and the reading parts (`althar-kit-reads`): areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

pub mod terminal;

// Group `lines` (switch `wip-lines`).

// Group `turn` (switch `wip-turn`).

// Group `asks` (switch `wip-asks`).

// Group `thread` (switch `wip-thread`).

// Group `panels` (switch `wip-panels`).

// The thread, second half: steps and their graphs, reviews, asks, cards and the canvas.

// What its tests draw in.
#[cfg(test)]
mod test_window;

// Steps and their graphs, and the review that runs as one.
#[cfg(feature = "wip-steps")]
pub mod graph;
#[cfg(feature = "wip-steps")]
pub mod plan;
#[cfg(feature = "wip-steps")]
pub mod review;
#[cfg(feature = "wip-steps")]
pub mod step;
#[cfg(feature = "wip-steps")]
pub mod step_graph;
#[cfg(feature = "wip-steps")]
pub mod work_step;
#[cfg(feature = "wip-steps")]
pub mod workbench;

// Reviews' drafts, lines and offers, a round, the merge line and a push asked for.
#[cfg(feature = "wip-reviews")]
pub mod merge_line;
#[cfg(feature = "wip-reviews")]
pub mod push_request;
#[cfg(feature = "wip-reviews")]
pub mod review_draft;
#[cfg(feature = "wip-reviews")]
pub mod review_line;
#[cfg(feature = "wip-reviews")]
pub mod review_offer;
#[cfg(feature = "wip-reviews")]
pub mod round;

// What asks the person: a permission, a question, a small change to ship, a checkout.
#[cfg(feature = "wip-asking")]
pub mod checkout_ask;
#[cfg(feature = "wip-asking")]
pub mod permission;
#[cfg(feature = "wip-asking")]
pub mod question;
#[cfg(feature = "wip-asking")]
pub mod small_change;

// Cards in the thread: a run, a file it made, and the asides beside it.
#[cfg(feature = "wip-cards")]
pub mod asides;
#[cfg(feature = "wip-cards")]
pub mod file_artifact;
#[cfg(feature = "wip-cards")]
pub mod run_card;

// The canvas: what an agent draws or writes for the person, in the thread and in a tab of its own.
#[cfg(feature = "wip-canvas")]
pub mod canvas;
