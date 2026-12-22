//! Pairing a phone with the window's workspace, wherever the window offers it (the renderer's `features/phones`).
//!
//! Not ported: whether each phone approves (`useApprovals.ts`), which only Settings › Computers shows, and the relay's
//! offer, which comes with the person's Althar account.

pub mod model;
#[cfg(feature = "views")]
pub mod view;
