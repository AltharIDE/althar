//! How calls cross: Effect's RPC worker protocol, in the wire's JSON, in length-prefixed frames on a byte stream. The
//! stream is the profile's private socket ([`local`]), a WebSocket to a workspace elsewhere ([`https`], not yet), or any
//! other the app opens, as a pipe to the runtime it starts ([`Connection::open`]).

mod connection;
pub mod frames;
mod handshake;
pub mod https;
pub mod local;

pub(crate) use connection::StreamChunks;
pub use connection::{API_VERSION_HEADER, Answer, Connection, Driver, LANE_HEADER};
pub use handshake::Handshake;
