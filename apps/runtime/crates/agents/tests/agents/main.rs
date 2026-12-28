//! The crate held to the TypeScript, and to real processes: what the registry, the programs, the connection and the
//! failures answer, against the vectors `packages/provider-adapters/tests/vectors` keeps, and the client against the fake
//! agent itself.

#[cfg(unix)]
mod connection;
mod driven;
mod failures;
#[cfg(unix)]
mod native;
#[cfg(unix)]
mod processes;
mod registry;
#[cfg(unix)]
mod sign_in;
mod support;
#[cfg(unix)]
mod tree;
#[cfg(unix)]
mod usage;
mod vectors;
