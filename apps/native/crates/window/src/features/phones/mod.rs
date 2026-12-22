//! Pairing a phone with the window's workspace, wherever the window offers it (the renderer's `features/phones`).
//!
//! Not ported: the relay's offer, which comes with the person's Althar account.

pub mod approvals;
pub mod model;
#[cfg(feature = "views")]
pub mod view;
