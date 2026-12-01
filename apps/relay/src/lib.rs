//! Althar's relay: lets a phone, or another computer, reach a home behind a router or a firewall without an open
//! port or a VPN. It is a blind pipe: the client's TLS runs end to end to the home and is pinned to the home's key,
//! so the relay never holds a key that can read or change what it carries.
//!
//! The contract is PROTOCOL.md beside this crate, and ARCHITECTURE.md says how the modules below meet it.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod canonical;
pub mod client_hello;
mod edwards;
pub mod frames;
pub mod h2io;
pub mod keys;
pub mod limits;
pub mod metrics;
pub mod names;
pub mod pass;
pub mod proxy;
pub mod splice;
pub mod time;
pub mod trust;
