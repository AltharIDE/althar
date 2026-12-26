//! A project's settings, as a view of the project under its header (the renderer's `features/projectSettings`).

pub mod artifacts;
#[cfg(feature = "views")]
pub mod code_view;
pub mod finish;
#[cfg(feature = "views")]
pub mod general_view;
pub mod model;
#[cfg(feature = "views")]
pub mod page;
#[cfg(feature = "views")]
pub mod running_view;
#[cfg(feature = "views")]
pub mod sections;
pub mod setups;
pub mod standing;
#[cfg(feature = "views")]
pub mod tasks_view;
pub mod tracker;
