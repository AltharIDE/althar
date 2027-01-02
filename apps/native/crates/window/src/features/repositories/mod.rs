//! A project's repositories, in its settings (the renderer's `features/repositories`): the map of them, each one's own
//! page, and one cloned into the project.

pub mod clone_into;
#[cfg(feature = "views")]
pub mod entries;
#[cfg(feature = "views")]
pub mod fork_offer;
pub mod model;
#[cfg(feature = "views")]
pub mod page_view;
#[cfg(feature = "views")]
pub mod view;
