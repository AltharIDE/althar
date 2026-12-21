//! The renderer's `features/workspaces`: workspaces elsewhere as the window shows them.
//!
//! - [`manage`]: Manage workspaces' model, by each workspace's projects; [`manage_view`] draws it.
//! - [`connect`]: Connect a workspace's form, over SSH or by a pairing code; `connect_view` draws it.
//! - `opening_view`: a workspace's window before it first connects, or why it didn't (`WorkspaceOpening`).

pub mod connect;
#[cfg(feature = "views")]
pub mod connect_view;
pub mod holds;
pub mod manage;
#[cfg(feature = "views")]
pub mod manage_view;
#[cfg(feature = "views")]
pub mod opening_view;
