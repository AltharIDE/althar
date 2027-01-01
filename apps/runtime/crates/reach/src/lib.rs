//! How other devices reach the workspace (packages/runtime/src/api/clients; ADR-119): each device paired with it, by a key
//! only the device has ([`identities`]); the codes that pair one ([`pairings`]); and the ways in, which take nobody who
//! hasn't proved such a key ([`door`]), on the workspace's own network by the certificate a device pinned as it paired
//! ([`network`], [`phones`]), or through Althar's relay ([`relay`]); and the private socket of this computer's command line
//! ([`local`]). What a phone may approve, by a key of its own that enrollment proved ([`approvals`]). And the person's window
//! made the workspace's owner, by its host ([`owner`]).
//!
//! None of it logs a code, a challenge, a signature or a key.

pub mod encoded;
mod error;

pub mod approvals;
pub mod certificates;
pub mod door;
pub mod identities;
pub mod local;
pub mod network;
pub mod owner;
pub mod pairings;
pub mod phones;
pub mod relay;

pub use error::{ReachError, refused};
