//! The finder (the renderer's `features/finder`): the one box that finds a project, a task, a setting or a command,
//! and what it lists as the person types.

pub mod catalog;
pub mod entries;
// The palette's model is the folder's, by the name the plan gives it.
#[allow(clippy::module_inception)]
pub mod finder;
pub mod held;
pub mod matching;
pub mod model;
#[cfg(feature = "views")]
mod morph;
pub mod ranked;
pub mod reveal_search;
#[cfg(feature = "views")]
pub mod screen;
#[cfg(feature = "views")]
pub mod view;
pub mod worker;
