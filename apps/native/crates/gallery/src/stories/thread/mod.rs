//! `packages/ui/src/thread`' stories, whose components are `crates/kit-thread`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

use crate::tree::Registry;

pub mod flow;
mod step;
mod code_block;
mod failed_logs;
mod inline;
mod mcp_act;
mod plan;
mod round;
mod snippet;
mod terminal;
mod thread;
mod tool;
mod turn;
mod clear_chat;
mod system_line;
mod relayed;
mod model_move;
mod althar_line;
mod arrived;
mod you;
mod task_face;
mod stuck;
mod worked_for;
mod reasoning;
mod not_brought_in;
mod thread_skeleton;
mod work_line;
mod work_step;
mod furniture;
mod started_task;
mod graph;
mod workbench;
mod selected_words;
mod thread_navigator;
mod sub_agents;
mod rate_limit;
mod shots;
mod evidence;
mod undo_turn;
mod step_graph;
mod computer_use;
mod asides;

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
}
