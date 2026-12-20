//! `packages/ui/src/chrome`' stories, whose components are `crates/kit-chrome`': how each component is made from a
//! story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the CSS-
//! module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery draws
//! a story").

pub mod chrome_button;
pub mod window_buttons;
#[cfg(feature = "chrome-wip-bar")]
pub mod back_crumb;
#[cfg(feature = "chrome-wip-bar")]
pub mod room_switch;
#[cfg(feature = "chrome-wip-bar")]
pub mod work_status;
#[cfg(feature = "chrome-wip-bar")]
pub mod project_switcher;
#[cfg(feature = "chrome-wip-bar")]
pub mod title_bar;
#[cfg(feature = "chrome-wip-task")]
pub mod run_button;
#[cfg(feature = "chrome-wip-task")]
pub mod task_menu;
#[cfg(feature = "chrome-wip-task")]
pub mod task_waits;
#[cfg(feature = "chrome-wip-task")]
pub mod task_header;
#[cfg(feature = "chrome-wip-task")]
pub mod task_parts;
#[cfg(feature = "chrome-wip-meters")]
pub mod load_meter;
#[cfg(feature = "chrome-wip-meters")]
pub mod plan_gauge;
pub mod run_place;
pub mod pane_layout;
#[cfg(feature = "chrome-wip-project")]
pub mod project_tabs;
#[cfg(feature = "chrome-wip-project")]
pub mod project_header;
#[cfg(feature = "chrome-wip-sheets")]
pub mod abandon_task;
#[cfg(feature = "chrome-wip-sheets")]
pub mod attach_pull_request;
#[cfg(feature = "chrome-wip-sheets")]
pub mod link_refused;
#[cfg(feature = "chrome-wip-sheets")]
pub mod quit_work;
#[cfg(feature = "chrome-wip-sheets")]
pub mod remove_project;
#[cfg(feature = "chrome-wip-sheets")]
pub mod report_problem;
#[cfg(feature = "chrome-wip-sheets")]
pub mod updates;
#[cfg(feature = "chrome-wip-finder")]
pub mod finder;
#[cfg(feature = "chrome-wip-finder")]
pub mod terminal_view;
#[cfg(feature = "chrome-wip-finder")]
pub mod status_line;
#[cfg(feature = "chrome-wip-finder")]
pub mod reach_line;
pub mod offline;
pub mod sign_in_ends;
pub mod update_ready;

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    chrome_button::register(registry);
    window_buttons::register(registry);
    #[cfg(feature = "chrome-wip-bar")]
    back_crumb::register(registry);
    #[cfg(feature = "chrome-wip-bar")]
    room_switch::register(registry);
    #[cfg(feature = "chrome-wip-bar")]
    work_status::register(registry);
    #[cfg(feature = "chrome-wip-bar")]
    project_switcher::register(registry);
    #[cfg(feature = "chrome-wip-bar")]
    title_bar::register(registry);
    #[cfg(feature = "chrome-wip-task")]
    run_button::register(registry);
    #[cfg(feature = "chrome-wip-task")]
    task_menu::register(registry);
    #[cfg(feature = "chrome-wip-task")]
    task_waits::register(registry);
    #[cfg(feature = "chrome-wip-task")]
    task_header::register(registry);
    #[cfg(feature = "chrome-wip-task")]
    task_parts::register(registry);
    #[cfg(feature = "chrome-wip-meters")]
    load_meter::register(registry);
    #[cfg(feature = "chrome-wip-meters")]
    plan_gauge::register(registry);
    run_place::register(registry);
    pane_layout::register(registry);
    #[cfg(feature = "chrome-wip-project")]
    project_tabs::register(registry);
    #[cfg(feature = "chrome-wip-project")]
    project_header::register(registry);
    #[cfg(feature = "chrome-wip-sheets")]
    abandon_task::register(registry);
    #[cfg(feature = "chrome-wip-sheets")]
    attach_pull_request::register(registry);
    #[cfg(feature = "chrome-wip-sheets")]
    link_refused::register(registry);
    #[cfg(feature = "chrome-wip-sheets")]
    quit_work::register(registry);
    #[cfg(feature = "chrome-wip-sheets")]
    remove_project::register(registry);
    #[cfg(feature = "chrome-wip-sheets")]
    report_problem::register(registry);
    #[cfg(feature = "chrome-wip-sheets")]
    updates::register(registry);
    #[cfg(feature = "chrome-wip-finder")]
    finder::register(registry);
    #[cfg(feature = "chrome-wip-finder")]
    terminal_view::register(registry);
    #[cfg(feature = "chrome-wip-finder")]
    status_line::register(registry);
    #[cfg(feature = "chrome-wip-finder")]
    reach_line::register(registry);
    offline::register(registry);
    sign_in_ends::register(registry);
    update_ready::register(registry);
    let _ = registry;
}
