//! How calls cross: Effect's RPC worker protocol, in the wire's JSON, in length-prefixed frames on a byte stream. The
//! stream is the profile's private socket ([`local`]), a pipe to the runtime the app starts ([`Connection::open`]), or a
//! workspace elsewhere: a server's over SSH ([`ssh`]), a distro's in WSL ([`wsl`]), each through a program's stdio
//! ([`program`], [`stdio`]), or a paired workspace's WebSocket over pinned TLS ([`https`], [`tls`], [`websocket`]),
//! paired by its code ([`pairing`]) with a device's key ([`device`]).

mod connection;
pub mod device;
pub mod frames;
mod handshake;
pub mod http;
pub mod https;
pub mod local;
pub mod pairing;
pub mod program;
pub mod ssh;
pub mod stdio;
pub mod tls;
pub mod websocket;
pub mod wsl;

pub(crate) use connection::StreamChunks;
pub use connection::{API_VERSION_HEADER, Answer, Connection, Driver, LANE_HEADER};
pub use handshake::Handshake;

/// A connection opened to a workspace elsewhere: the connection, its driver (which the caller runs), and who the
/// workspace took it for.
pub struct Opened {
    pub connection: Connection,
    pub driver: Driver,
    pub identity: crate::generated::ClientIdentity,
}
