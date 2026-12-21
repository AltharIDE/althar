//! The kit's thread area, `packages/ui/src/thread`: a conversation's items, turn by turn. It stands on `althar-kit`
//! alone and the reading parts (`althar-kit-reads`): areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.

pub mod thread;
pub mod turn;
pub mod part;
pub mod terminal;
pub mod tool;
pub mod thread_skeleton;
pub mod not_brought_in;
pub mod you;
pub mod step;
pub mod inline;
pub mod snippet;
pub mod arrived;
pub mod althar_line;
pub mod worked_for;
pub mod model_move;
pub mod code_block;
pub mod reasoning;
pub mod plan;
pub mod relayed;
pub mod round;
pub mod failed_logs;
pub mod mcp_act;
pub mod system_line;
pub mod virtual_blocks;

#[cfg(test)]
mod flow_test;
pub mod work_line;
pub mod clear_chat;
pub mod work_step;
pub mod stuck;
pub mod note_details;
pub mod sub_agents;
pub mod furniture;
pub mod rate_limit;
pub mod started_task;
pub mod graph;
pub mod undo_turn;
pub mod shots;
pub mod task_face;
pub mod workbench;
pub mod evidence;
pub mod thread_navigator;
pub mod selected_words;
pub mod step_graph;
pub mod computer_use;
pub mod asides;
