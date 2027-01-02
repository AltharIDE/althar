//! A phone that approves (ADR-119): its approval key, enrolled by the workspace's owner and proved by its platform's
//! attestation ([`approvers`], [`attestation`]), signs a one-use challenge for each call the person's own window could make
//! and a socket can't ([`challenges`]), bound to the state the call acts on ([`revisions`]). A device of a workspace on a
//! server confirms a permission by a security key instead ([`security_keys`]).

pub mod approvers;
pub mod attestation;
pub mod challenges;
mod revisions;
pub mod security_keys;
