//! The kit's thread area, `packages/ui/src/thread`: a conversation's items, turn by turn. It stands on `althar-kit`
//! alone and the reading parts (`althar-kit-reads`): areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how it is made from it and shown to match.

pub mod althar_line;
pub mod arrived;
pub mod code_block;
pub mod failed_logs;
pub mod inline;
pub mod mcp_act;
pub mod model_move;
pub mod not_brought_in;
pub mod part;
pub mod plan;
pub mod reasoning;
pub mod relayed;
pub mod round;
pub mod snippet;
pub mod step;
pub mod system_line;
pub mod terminal;
pub mod thread;
pub mod thread_skeleton;
pub mod tool;
pub mod turn;
pub mod virtual_blocks;
pub mod worked_for;
pub mod you;

pub mod artifact_drawing;
pub mod artifact_head;
pub mod artifact_picture;
pub mod asides;
pub mod boards_controls;
pub mod canvas_chip;
pub mod canvas_line;
pub mod canvas_panel;
pub mod checkout_ask;
pub mod clear_chat;
pub mod computer_use;
pub mod doc_panel;
pub mod document;
pub mod evidence;
pub mod external;
pub mod file_artifact;
#[cfg(test)]
mod flow_test;
pub mod furniture;
pub mod gallery;
pub mod graph;
#[cfg(test)]
mod half_written_test;
pub mod merge_line;
pub mod note_details;
pub mod permission;
pub mod permission_answers;
pub mod push_request;
pub mod question;
pub mod rate_limit;
pub mod review;
pub mod review_draft;
pub mod review_line;
pub mod review_offer;
pub mod reviewer;
pub mod run_card;
pub mod save_to_repo;
pub mod selected_words;
pub mod selecting;
pub mod shots;
pub mod small_change;
pub mod started_task;
pub mod step_graph;
pub mod stuck;
pub mod sub_agents;
pub mod table_panel;
pub mod task_face;
pub mod thread_navigator;
pub mod undo_turn;
pub mod work_line;
pub mod work_step;
pub mod workbench;

#[cfg(test)]
pub(crate) mod harness;

/// The key context of an ask's choice, a radio or a checkbox, while it has the keys: on the web it is an `input`, whose
/// keys a screen leaves alone.
pub const CHOICE: &str = "AltharChoice";
