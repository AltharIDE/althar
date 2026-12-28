//! How the runtime talks to coding agents: what each agent is, how its program is found, started and stopped, what it
//! says over the Agent Client Protocol, and why one failed. What `packages/provider-adapters` is to the TypeScript
//! runtime; the README says what of it is here.
#![warn(missing_docs)]

pub mod connection;
mod dates;
pub mod failures;
pub mod json;
pub mod native;
pub mod paths;
pub mod processes;
pub mod programs;
pub mod registry;
pub mod secret;
pub mod servers;
pub mod sign_in;
pub mod system;
pub mod usage;
pub mod web;
