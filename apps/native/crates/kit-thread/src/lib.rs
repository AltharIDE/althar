//! The kit's thread area, `packages/ui/src/thread`: a conversation's items, turn by turn. It stands on `althar-kit`
//! alone and the reading parts (`althar-kit-reads`): areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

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

pub mod asides;
pub mod clear_chat;
pub mod computer_use;
pub mod evidence;
#[cfg(test)]
mod flow_test;
pub mod furniture;
pub mod graph;
pub mod note_details;
pub mod rate_limit;
pub mod selected_words;
pub mod shots;
pub mod started_task;
pub mod step_graph;
pub mod stuck;
pub mod sub_agents;
pub mod task_face;
pub mod thread_navigator;
pub mod undo_turn;
pub mod work_line;
pub mod work_step;
pub mod workbench;
