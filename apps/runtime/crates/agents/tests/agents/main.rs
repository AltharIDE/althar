//! The crate held to the TypeScript, and to real processes: what the registry, the programs, the connection and the
//! failures answer, against the vectors `packages/provider-adapters/tests/vectors` keeps, and the client against the fake
//! agent itself.

mod driven;
mod failures;
#[cfg(unix)]
mod processes;
mod registry;
mod support;
mod vectors;
