//! What a project's agents do on their own (the renderer's `features/rules`).

#[cfg(feature = "views")]
pub mod command_composer;
pub mod lists;
pub mod model;
pub mod sandbox_groups;
#[cfg(feature = "views")]
pub mod sandbox_list;
#[cfg(feature = "views")]
pub mod view;
