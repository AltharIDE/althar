//! `packages/ui/src/thread`' stories, whose components are `crates/kit-thread`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

use crate::tree::Registry;

mod althar_line;
mod arrived;
mod asides;
mod clear_chat;
mod code_block;
mod computer_use;
mod evidence;
mod failed_logs;
pub mod flow;
mod furniture;
mod graph;
mod inline;
mod mcp_act;
mod model_move;
mod not_brought_in;
mod plan;
mod played_turn;
mod rate_limit;
mod reasoning;
mod relayed;
mod round;
mod selected_words;
mod shots;
mod snippet;
mod started_task;
mod step;
mod step_graph;
mod stuck;
mod sub_agents;
mod system_line;
mod task_face;
mod terminal;
#[allow(
    clippy::module_inception,
    reason = "each component's stories are a module named after it, Thread's too"
)]
mod thread;
mod thread_navigator;
mod thread_skeleton;
mod tool;
mod turn;
mod undo_turn;
mod work_line;
mod work_step;
mod workbench;
mod worked_for;
mod you;

pub mod artifact_drawing;
pub mod artifact_head;
pub mod artifact_picture;
pub mod canvas;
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

pub fn register(registry: &mut Registry) {
    code_block::register(registry);
    step_graph::register(registry);
    failed_logs::register(registry);
    inline::register(registry);
    mcp_act::register(registry);
    plan::register(registry);
    round::register(registry);
    snippet::register(registry);
    terminal::register(registry);
    step::register(registry);
    thread::register(registry);
    tool::register(registry);
    turn::register(registry);
    you::register(registry);
    task_face::register(registry);
    stuck::register(registry);
    worked_for::register(registry);
    reasoning::register(registry);
    thread_skeleton::register(registry);
    not_brought_in::register(registry);
    arrived::register(registry);
    althar_line::register(registry);
    model_move::register(registry);
    relayed::register(registry);
    system_line::register(registry);
    clear_chat::register(registry);
    work_line::register(registry);
    work_step::register(registry);
    furniture::register(registry);
    started_task::register(registry);
    graph::register(registry);
    workbench::register(registry);
    selected_words::register(registry);
    thread_navigator::register(registry);
    sub_agents::register(registry);
    rate_limit::register(registry);
    shots::register(registry);
    evidence::register(registry);
    undo_turn::register(registry);
    computer_use::register(registry);
    asides::register(registry);
    checkout_ask::register(registry);
    doc_panel::register(registry);
    document::register(registry);
    push_request::register(registry);
    review_line::register(registry);
    review_offer::register(registry);
    reviewer::register(registry);
    gallery::register(registry);
    table_panel::register(registry);
    merge_line::register(registry);
    external::register(registry);
    question::register(registry);
    small_change::register(registry);
    run_card::register(registry);
    file_artifact::register(registry);
    permission::register(registry);
    artifact_drawing::register(registry);
    artifact_picture::register(registry);
    canvas::register(registry);
    permission_answers::register(registry);
    artifact_head::register(registry);
    save_to_repo::register(registry);
    review::register(registry);
    review_draft::register(registry);
}
