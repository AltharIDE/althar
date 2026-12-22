//! Where the window starts (the renderer's `features/start`): the first screen, before there is any project or chat, or
//! while the runtime doesn't answer: the welcome.
//!
//! Not ported yet: the welcome of a workspace elsewhere with no projects (`useWorkspaceWelcome`), but for what it reads
//! ([`workspace_needs`]).

pub mod first_project;
pub mod model;
#[cfg(feature = "views")]
pub mod screen;
pub mod welcome;
pub mod workspace_needs;
