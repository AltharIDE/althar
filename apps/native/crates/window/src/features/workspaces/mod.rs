//! The renderer's `features/workspaces`: workspaces elsewhere as the window shows them.
//!
//! - [`manage`]: Manage workspaces' model, by each workspace's projects; [`manage_view`] draws it.
//! - [`connect`]: Connect a workspace's form, over SSH or by a pairing code; `connect_view` draws it.
//! - [`edit`]: Edit connection's model, a saved workspace's host changed; `edit_view` draws it.
//! - [`holds`]: how a part of a screen holds on another computer's workspace; `holds_view` draws it.
//! - `opening_view`: a workspace's window before it first connects, or why it didn't (`WorkspaceOpening`).

pub mod connect;
#[cfg(feature = "views")]
pub mod connect_view;
pub mod edit;
#[cfg(feature = "views")]
pub mod edit_view;
pub mod holds;
#[cfg(feature = "views")]
pub mod holds_view;
pub mod manage;
#[cfg(feature = "views")]
pub mod manage_view;
#[cfg(feature = "views")]
pub mod opening_view;
