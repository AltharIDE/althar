//! The renderer's `features/workspaces`: workspaces elsewhere as the window shows them.
//!
//! - [`manage`]: Manage workspaces' model, by each workspace's projects; [`manage_view`] draws it.
//! - [`connect`]: Connect a workspace's form, over SSH or by a pairing code; `connect_view` draws it.
//! - [`edit`]: Edit connection's model, a saved workspace's host changed; `edit_view` draws it.
//! - [`menu`]: the workspaces' menu, every workspace but the window's own and how each stands; `menu_view` draws it.
//! - [`report`]: what this window tells the app of its projects, for every window's Manage workspaces.
//! - [`holds`]: how a part of a screen holds on another computer's workspace; `holds_view` draws it.
//! - [`setup`]: Setting a workspace up over SSH or in WSL, its troubles, steps, buttons and chip as words and states; `connect_view` draws it.
//! - [`folder_offer`]: a folder in a WSL distro, chosen on New project, offered as a project there; `folder_offer_view` draws it.
//! - [`window_workspace`]: the workspace a window is on, by name, and what the window may do of its computers there.
//! - `opening_view`: a workspace's window before it first connects, or why it didn't (`WorkspaceOpening`).

#[cfg(feature = "views")]
pub mod behind_view;
pub mod connect;
#[cfg(feature = "views")]
pub mod connect_view;
pub mod edit;
#[cfg(feature = "views")]
pub mod edit_view;
#[cfg(feature = "views")]
pub mod experimental;
pub mod folder_offer;
#[cfg(feature = "views")]
pub mod folder_offer_view;
pub mod holds;
#[cfg(feature = "views")]
pub mod holds_view;
pub mod manage;
#[cfg(feature = "views")]
pub mod manage_view;
pub mod menu;
#[cfg(feature = "views")]
pub mod menu_view;
#[cfg(feature = "views")]
pub mod opening_view;
pub mod report;
pub mod setup;
#[cfg(feature = "views")]
mod steps_view;
#[cfg(feature = "views")]
pub mod updating;
pub mod window_workspace;
