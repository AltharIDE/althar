//! What a client keeps of its workspace (docs/plans/sync.md, 2.2; docs/plans/native.md, "The data layer"): the objects
//! the feed sends, by kind and id; the collections screens show, each knowing how much of itself it holds; the presses
//! held until what they caused arrives; and where it stands in each of the workspace's logs.
//!
//! It is the TypeScript store (`@althar/client-store`) ported, held to it by vectors its oracle's seeded runs make
//! (tests/vectors, written by apps/native/scripts/storeVectors.ts). It has no GPUI in it, so the phone may share it.
//!
//! - [`store::Store`] keeps it, and says what a screen reads ([`store::Snapshot`]); nothing in it waits or reads a clock.
//! - [`screens`] work what a screen shows out of a snapshot, the same while its parts are.
//! - [`sync::Driver`] keeps the store current with its workspace: it watches the feed, reads what screens hold, and
//!   holds each press until what it caused arrives, over a [`sync::Workspace`] and a [`sync::Clock`] it is given.
//! - [`kept`] is where a client keeps the store between runs.

pub mod kept;
pub mod screens;
pub mod store;
pub mod sync;
#[cfg(feature = "testing")]
pub mod testing;
pub mod wire;
