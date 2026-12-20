//! The kit's chrome area, `packages/ui/src/chrome`: the window's bars, tabs, sheets and meters. It stands on
//! `althar-kit` alone: areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.
//!
//! A module still being written is behind its group's switch (`wip-<group>`, crates/kit/PORTING.md, "Rules"), so the
//! crate everyone builds keeps compiling; the switch comes off a module once it compiles and passes clippy.

#[cfg(feature = "wip-bar")]
pub mod chrome_button;
#[cfg(feature = "wip-bar")]
pub mod window_buttons;
#[cfg(feature = "wip-bar")]
pub mod back_crumb;
#[cfg(feature = "wip-bar")]
pub mod room_switch;
#[cfg(feature = "wip-bar")]
pub mod work_status;
#[cfg(feature = "wip-bar")]
pub mod project_switcher;
#[cfg(feature = "wip-bar")]
pub mod title_bar;
#[cfg(feature = "wip-task")]
pub mod run_button;
#[cfg(feature = "wip-task")]
pub mod task_menu;
#[cfg(feature = "wip-task")]
pub mod task_waits;
#[cfg(feature = "wip-task")]
pub mod task_header;
#[cfg(feature = "wip-task")]
pub mod task_parts;
#[cfg(feature = "wip-meters")]
pub mod load_meter;
#[cfg(feature = "wip-meters")]
pub mod plan_gauge;
#[cfg(feature = "wip-project")]
pub mod run_place;
#[cfg(feature = "wip-project")]
pub mod pane_layout;
#[cfg(feature = "wip-project")]
pub mod project_tabs;
#[cfg(feature = "wip-project")]
pub mod project_header;
#[cfg(feature = "wip-sheets")]
pub mod abandon_task;
#[cfg(feature = "wip-sheets")]
pub mod attach_pull_request;
#[cfg(feature = "wip-sheets")]
pub mod link_refused;
#[cfg(feature = "wip-sheets")]
pub mod quit_work;
#[cfg(feature = "wip-sheets")]
pub mod remove_project;
#[cfg(feature = "wip-sheets")]
pub mod report_problem;
#[cfg(feature = "wip-sheets")]
pub mod updates;
#[cfg(feature = "wip-finder")]
pub mod finder;
#[cfg(feature = "wip-finder")]
pub mod terminal_view;
#[cfg(feature = "wip-finder")]
pub mod status_line;
#[cfg(feature = "wip-finder")]
pub mod reach_line;
#[cfg(feature = "wip-finder")]
pub mod offline;
#[cfg(feature = "wip-finder")]
pub mod sign_in_ends;
#[cfg(feature = "wip-finder")]
pub mod update_ready;
