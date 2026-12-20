//! A workspace on another computer, as a device paired with it reaches it (`@althar/transport-node`'s `https/`). Not
//! yet: what follows says how it fits, so it is added behind the same [`Connection`](super::Connection).
//!
//! 1. The device's proof, over HTTPS to the workspace's origin, pinned to the key its pairing code gave
//!    (`tlsKeyPin`, with its certificate as a trust anchor): `POST /v1/connections/challenge` with `{ homeId,
//!    deviceId }` answers a `ClientChallenge` (its API version first: one of another major is refused there); the
//!    device signs `clientChallengeMessage` with its Ed25519 key and sends the proof as `Authorization: Althar-Device
//!    <base64url of { challenge, signature }>`.
//! 2. A WebSocket to `wss://<origin>/v1/api` with that header, binary messages only, no compression: the messages'
//!    bytes are one byte stream carrying the same length-prefixed frames as the local socket, so the WebSocket's two
//!    halves as `AsyncRead` and `AsyncWrite` go to `Connection::open` with `Handshake::Proved`, which reads the
//!    workspace's `Authenticated` and its ready. A ping every 30 seconds, and the connection dropped when one goes
//!    unanswered, keep a half-open peer from holding it.
//! 3. Where the workspace's own address doesn't answer within 4 seconds, its relay names, in order: TCP to the relay
//!    region's nodes, the workspace's relay name in TLS and Host, the same pin deciding.

use serde::{Deserialize, Serialize};

use super::connection::{Connection, Driver};
use crate::ApiError;
use crate::generated::ClientIdentity;

/// A workspace as a device paired with it knows it (the contract's `HttpsWorkspaceTarget`), as homes.json keeps it: its
/// id under `homeId`, the key it had before, so a window of another release reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpsTarget {
    /// `https://host[:port]`, without a path.
    pub origin: String,
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub device_id: String,
    /// The SHA-256 of the workspace's TLS key (its SPKI's DER), in hex, as its pairing code gave it.
    pub tls_key_pin: String,
    /// The workspace's certificate, base64url DER: a saved preview target may lack it, and is paired again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_certificate: Option<String>,
    /// The workspace's names at Althar's relay, in the order to try them, as it last said them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relays: Option<Vec<String>>,
}

/// Connects to a workspace over HTTPS. Not yet: it says so as a refusal a window can show.
pub async fn open(
    target: &HttpsTarget,
) -> Result<(Connection, Driver, ClientIdentity), Box<ApiError>> {
    Err(ApiError::new(
        "HostUnavailable",
        "This Althar can't reach a workspace on another computer yet.",
    )
    .with_detail(format!("no HTTPS transport for {}", target.origin)))
}
