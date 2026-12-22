//! A project's board (the renderer's `features/board`): which lane each task and call goes in, the cards the lanes
//! draw, and what the person does on them.

pub mod arrived;
pub mod artifacts;
pub mod cards;
pub mod folds;
#[cfg(feature = "views")]
pub mod landing;
pub mod lanes;
pub mod model;
pub mod needs;
pub mod running_order;
pub mod runs_on;
#[cfg(feature = "views")]
pub mod screen;
pub mod started;
#[cfg(feature = "views")]
pub mod view;
pub mod work_actions;
