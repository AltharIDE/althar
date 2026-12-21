//! The renderer's `features/workspaces`: workspaces elsewhere as the window shows them.
//!
//! - [`manage`]: Manage workspaces' model, by each workspace's projects; [`manage_view`] draws it.
//! - `opening_view`: a workspace's window before it first connects, or why it didn't (`WorkspaceOpening`).

pub mod manage;
#[cfg(feature = "views")]
pub mod manage_view;
#[cfg(feature = "views")]
pub mod opening_view;
