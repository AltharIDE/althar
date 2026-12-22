//! Pairing a phone with the window's workspace (the renderer's `features/phones`), from the workspaces menu and from
//! Settings › Computers: a code made as it opens and asked after until a phone uses it ([`pairing`]), what the workspace
//! has paired ([`paired`]), and the dialog of both ([`view`]).
//!
//! Not ported: whether each paired phone approves (`useApprovals.ts`), which only Settings › Computers says; and the
//! relay's offer in the dialog (`shared/relay`).

pub mod days;
pub mod paired;
pub mod pairing;
#[cfg(feature = "views")]
pub mod view;
