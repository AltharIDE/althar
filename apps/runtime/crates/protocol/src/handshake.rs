//! How a client of the profile's private socket says who it is, the workspace's side (`accept` in
//! `packages/runtime/src/api/clients/apiSocket.ts`): its Hello names the workspace and the API version it speaks, with
//! the socket's secret; the workspace answers who it took the connection for, and only then serves it. Anything else, or
//! nothing within ten seconds, is closed saying nothing. A device's proof by its key is the workspace's to add with its
//! identities.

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
        let hello = wire::decode_json(&body).ok()?;
        said_secret(&hello, door).then(|| ClientIdentity {
            workspace_id: door.workspace_id.clone(),
            actor_id: door.person_id.clone(),
            device_id: door.device_id.clone(),
            role: ClientRole::Socket,
            extra: Map::new(),
        })
    })
    .await
    .ok()??;
    let authenticated = json!({
        "type": "Authenticated",
        "identity": serde_json::to_value(&identity).ok()?,
        "apiVersion": API_VERSION,
    });
    let body = wire::encode_json(&authenticated).ok()?;
    write_frame(writer, &body).await.ok()?;
    Some(identity)
}

/// Whether a Hello is one for this workspace and its API version, with the secret, in lower-case hexadecimal as the
/// TypeScript's schema takes it: compared in time that doesn't say how much of it was right.
fn said_secret(hello: &Value, door: &SecretDoor) -> bool {
    let text = |at: &str| hello.pointer(at).and_then(Value::as_str);
    let secret = text("/auth/secret").unwrap_or_default();
    hello.get("type") == Some(&json!("Hello"))
        && hello.get("protocol") == Some(&json!(1))
        && text("/workspaceId") == Some(door.workspace_id.as_str())
        && hello.get("apiVersion").and_then(Value::as_i64) == Some(API_VERSION)
        && text("/auth/kind") == Some("secret")
        && secret.len() == 64
        && secret
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        && same(secret.as_bytes(), door.secret.as_bytes())
}

/// Equal, in time that depends on the length alone.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |differ, (x, y)| differ | (x ^ y)) == 0
}
