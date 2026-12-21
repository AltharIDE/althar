//! The renderer's `features/workspaces`: workspaces elsewhere as the window shows them.
//!
//! - [`manage`]: Manage workspaces' model, by each workspace's projects; [`manage_view`] draws it.

pub mod manage;
#[cfg(feature = "views")]
pub mod manage_view;
