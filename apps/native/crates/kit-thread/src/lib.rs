//! The kit's thread area, `packages/ui/src/thread`: a conversation's items, turn by turn. It stands on `althar-kit`
//! alone and the reading parts (`althar-kit-reads`): areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

pub mod artifact_drawing;
pub mod artifact_head;
pub mod artifact_picture;
pub mod board_download;
pub mod boards_controls;
pub mod canvas_chip;
pub mod canvas_line;
pub mod canvas_panel;
pub mod checkout_ask;
pub mod doc_panel;
pub mod document;
pub mod external;
pub mod file_artifact;
pub mod gallery;
pub mod merge_line;
pub mod permission;
pub mod permission_answers;
pub mod push_request;
pub mod question;
pub mod review;
pub mod review_draft;
pub mod review_line;
pub mod review_offer;
pub mod reviewer;
pub mod run_card;
pub mod save_to_repo;
pub mod small_change;
pub mod table_panel;

#[cfg(test)]
pub(crate) mod harness;
