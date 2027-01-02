//! How a client of the profile's private socket says who it is, the workspace's side (`accept` in
//! `packages/runtime/src/api/clients/apiSocket.ts`): its Hello names the workspace and the API version it speaks, with
//! the socket's secret; the workspace answers who it took the connection for, and only then serves it. Anything else, or
//! nothing within ten seconds, is closed saying nothing. A device's proof by its key is the workspace's to add with its
//! identities (`crates/reach/src/local.rs`).

use std::time::Duration;

use althar_wire::API_VERSION;
use althar_wire::generated::{ClientIdentity, ClientRole};
use althar_wire::wire;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::frames::{AUTH_FRAME_LIMIT, read_frame, write_frame};

/// How long a client has to say who it is.
pub const HANDSHAKE_TIME: Duration = Duration::from_secs(10);

/// What a workspace takes a socket's client by: its id, the socket's secret, and who a client with the secret is.
#[derive(Clone)]
pub struct SecretDoor {
    pub workspace_id: String,
    /// 64 hexadecimal digits, as the profile's `endpoint.json` says them.
    pub secret: String,
    pub person_id: String,
    pub device_id: String,
}

impl std::fmt::Debug for SecretDoor {
    /// Never the secret, which a log would otherwise keep.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "SecretDoor {{ workspace_id: {:?} }}",
            self.workspace_id
        )
    }
}

/// Takes a client that says who it is with the secret, answering who it took it for: a socket, the person on the
/// workspace's own device. `None` where it didn't, or not in time: the connection is to be closed, nothing said.
pub async fn accept_secret<R, W>(
    reader: &mut R,
    writer: &mut W,
    door: &SecretDoor,
) -> Option<ClientIdentity>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let identity = tokio::time::timeout(HANDSHAKE_TIME, async {
        let body = read_frame(reader, AUTH_FRAME_LIMIT).await.ok()??;
        match hello(&body, &door.workspace_id)? {
            Proves::Secret(secret) => door.opens(&secret),
            Proves::Device(_) => None,
        }
    })
    .await
    .ok()??;
    write_frame(writer, &authenticated(&identity)?).await.ok()?;
    Some(identity)
}

/// How a client says it proves who it is.
#[derive(Clone, PartialEq, Eq)]
pub enum Proves {
    /// By the socket's secret, as it said it.
    Secret(String),
    /// By the key of a device registered with the workspace, by its id.
    Device(String),
}

/// A client's first frame, where it is a Hello for this workspace, in its API version: how it proves who it is.
pub fn hello(body: &[u8], workspace_id: &str) -> Option<Proves> {
    let hello = wire::decode_json(body).ok()?;
    let text = |at: &str| hello.pointer(at).and_then(Value::as_str);
    let is_for_us = hello.get("type") == Some(&json!("Hello"))
        && hello.get("protocol") == Some(&json!(1))
        && text("/workspaceId") == Some(workspace_id)
        && hello.get("apiVersion").and_then(Value::as_i64) == Some(API_VERSION);
    if !is_for_us {
        return None;
    }
    match text("/auth/kind")? {
        "secret" => Some(Proves::Secret(text("/auth/secret")?.to_owned())),
        "device" => Some(Proves::Device(text("/auth/deviceId")?.to_owned())),
        _ => None,
    }
}

/// What a client taken is answered, before anything else: who it was taken for.
pub fn authenticated(identity: &ClientIdentity) -> Option<Vec<u8>> {
    let said = json!({
        "type": "Authenticated",
        "identity": serde_json::to_value(identity).ok()?,
        "apiVersion": API_VERSION,
    });
    wire::encode_json(&said).ok()
}

impl SecretDoor {
    /// Who a client with this secret is, where it is the door's, in lower-case hexadecimal as the TypeScript's schema takes it:
    /// compared in time that doesn't say how much of it was right.
    pub fn opens(&self, secret: &str) -> Option<ClientIdentity> {
        let is_written = secret.len() == 64
            && (secret.bytes()).all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        (is_written && same(secret.as_bytes(), self.secret.as_bytes())).then(|| ClientIdentity {
            workspace_id: self.workspace_id.clone(),
            actor_id: self.person_id.clone(),
            device_id: self.device_id.clone(),
            role: ClientRole::Socket,
            extra: Map::new(),
        })
    }
}

/// Equal, in time that depends on the length alone.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |differ, (x, y)| differ | (x ^ y)) == 0
}
