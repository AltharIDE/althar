//! A workspace for the contract's clients' tests, served by Rust: the counterpart of
//! `apps/native/scripts/contractServer.ts`, answering the same few calls the same way, every other dying, over a private
//! socket as the runtime serves it. The native client's tests (`apps/native/crates/contract/tests/server.rs`, with
//! `ALTHAR_CONTRACT_SERVER` naming this program) and the TypeScript client's
//! (`packages/transport-node/tests/stream/rustServer.test.ts`) run against it.
//!
//!   cargo run -p althar-protocol --example contract_server -- <socket> <workspace id> <secret>
//!
//! It says `listening` once it takes connections, and ends when its input closes. Its thread is made of the contract's
//! schemas (`thread.json`: `ThreadSnapshot` sampled with the seed `thread`, and six `ThreadItem`s with `thread:items`, as
//! the TypeScript server samples its own).

// A test may start a bare task: the rule is the runtime's, whose work a test waits for by name.
#![allow(clippy::disallowed_methods)]

#[cfg(unix)]
mod server;

#[cfg(unix)]
fn main() {
    server::main();
}

/// The private socket is a named pipe on Windows, which the protocol doesn't serve yet.
#[cfg(not(unix))]
fn main() {
    eprintln!("This workspace is served on a Unix socket alone.");
    std::process::exit(2);
}
