//! The kit's chrome area, `packages/ui/src/chrome`: the window's bars, tabs, sheets and meters. It stands on
//! `althar-kit` alone: areas never import each other (`packages/ui/layers.js`).
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how one is ported and shown to match.
//!
//! A module still being written is behind its group's switch (`wip-<group>`, crates/kit/PORTING.md, "Rules"), so the
//! crate everyone builds keeps compiling; the switch comes off a module once it compiles and passes clippy.

pub mod abandon_task;
pub mod attach_pull_request;
#[cfg(feature = "wip-bar")]
pub mod back_crumb;
pub mod chrome_button;
#[cfg(feature = "wip-finder")]
pub mod finder;
pub mod link_refused;
pub mod load_meter;
pub mod offline;
pub mod pane_layout;
#[cfg(feature = "wip-meters")]
pub mod plan_gauge;
#[cfg(feature = "wip-project")]
pub mod project_header;
#[cfg(feature = "wip-bar")]
pub mod project_switcher;
#[cfg(feature = "wip-project")]
pub mod project_tabs;
pub mod quit_work;
pub mod reach_line;
pub mod remove_project;
#[cfg(feature = "wip-sheets")]
pub mod report_problem;
#[cfg(feature = "wip-bar")]
pub mod room_switch;
pub mod run_button;
pub mod run_place;
mod sheet;
pub mod sign_in_ends;
#[cfg(feature = "wip-finder")]
pub mod status_line;
#[cfg(feature = "wip-task")]
pub mod task_header;
#[cfg(feature = "wip-task")]
pub mod task_menu;
#[cfg(feature = "wip-task")]
pub mod task_parts;
#[cfg(feature = "wip-task")]
pub mod task_waits;
#[cfg(feature = "wip-finder")]
pub mod terminal_view;
#[cfg(feature = "wip-bar")]
pub mod title_bar;
pub mod update_ready;
#[cfg(feature = "wip-sheets")]
pub mod updates;
pub mod window_buttons;
#[cfg(feature = "wip-bar")]
pub mod work_status;

/// A handler told a yes or no: a part opened or closed, a switch turned.
pub type OnBool = std::rc::Rc<dyn Fn(bool, &mut gpui_kit::Window, &mut gpui_kit::App)>;
/// A handler told only that it happened.
pub type OnPress = std::rc::Rc<dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)>;
