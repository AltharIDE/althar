//! Where the window starts (the renderer's `features/start`): the first screen, before there is any project or chat, or
//! while the runtime doesn't answer: the welcome.
//!
//! And the welcome of a workspace on another computer with no projects yet ([`workspace_view`]).

pub mod first_project;
pub mod model;
#[cfg(feature = "views")]
pub mod screen;
pub mod welcome;
pub mod workspace_needs;
#[cfg(feature = "views")]
pub mod workspace_view;
