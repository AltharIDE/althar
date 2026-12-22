//! Pairing a phone with the window's workspace, wherever the window offers it (the renderer's `features/phones`).
//!
//! [`approvals`] says whether each phone approves, which only Settings › Computers shows.

pub mod approvals;
pub mod model;
#[cfg(feature = "views")]
pub mod view;
