//! What the host is told and keeps (apps/host/src/config): its options, its configured paths, files only this account reads,
//! and how it fails.

pub mod configuration;
pub mod error;
pub mod options;
pub(crate) mod private;
