//! Where the window starts (the renderer's `features/start`): the first screen, before there is any project or chat, or
//! while the runtime doesn't answer: the welcome.
//!
//! Not ported yet: the door before it (the person's Althar account, behind its feature flag), a workspace elsewhere with
//! no projects (`useWorkspaceWelcome`), and making the first project of a clone or a new repository, which wait for New
//! project's draft (`features/newProject`).

pub mod first_project;
pub mod model;
#[cfg(feature = "views")]
pub mod screen;
pub mod welcome;
