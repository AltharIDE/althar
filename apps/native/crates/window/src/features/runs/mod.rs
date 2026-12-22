//! What a project runs with no agent (the renderer's `features/runs`): the list its screens keep, and the dialogs that add
//! one and change one, and the Run button with where it runs, on a project's front and a task's bar.

#[cfg(feature = "views")]
pub mod dialogs_view;
pub mod model;
pub mod places;
pub mod running;
#[cfg(feature = "views")]
pub mod running_view;
