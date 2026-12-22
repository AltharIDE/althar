//! A task's screen (the renderer's `features/task`): its conversation, what it made, and the steps it went through, under
//! one header.

#[cfg(feature = "views")]
pub mod calls_view;
#[cfg(feature = "views")]
pub mod composer_view;
pub mod goal;
pub mod model;
pub mod opening;
#[cfg(feature = "views")]
pub mod rounds_view;
#[cfg(feature = "views")]
pub mod screen;
pub mod standing;
pub mod stuck;
#[cfg(feature = "views")]
pub mod stuck_view;
