//! The runtime's protocol (docs/plans/native/runtime.md, 1.2 and 1.6): the API served as the TypeScript runtime serves
//! it, Effect's RPC over length-prefixed frames of the wire's JSON ([`server`], [`frames`]), with each call held to what
//! the contract declares of it before its handler runs: the API version its request speaks and who may make it
//! ([`rules`]), and the lane it runs in ([`lanes`]). The native app's windows come over the one pipe it starts the runtime
//! with ([`pipe`]). A client of the profile's private socket says who it is first
//! ([`handshake`]). The calls are answered through `althar-wire`'s area traits, by the runtime; nothing here does work.

pub mod approval;
pub mod frames;
pub mod handshake;
pub mod lanes;
pub mod pipe;
pub mod rules;
pub mod server;

pub use lanes::Behind;
pub use rules::{Headers, Refusal, Workspace};
pub use server::{Authority, Caller, Connection, Ended, serve, serve_frames};
