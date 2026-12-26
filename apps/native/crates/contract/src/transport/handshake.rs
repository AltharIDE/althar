//! How a connection says who it is before its first call (`@althar/transport-node`'s `authenticateApiClient`): a Hello,
//! the workspace's answer naming who it took the connection for, and then the RPC server's own ready, `[0]`. Every frame
//! of it is the wire's JSON, as the calls' are.

use std::time::Duration;

use futures_lite::{AsyncRead, AsyncWrite, FutureExt as _};
use serde::Deserialize;
use serde_json::{Value, json};

use super::frames::{AUTH_FRAME_LIMIT, MAX_FRAME, read_frame, write_frame};
use crate::generated::{ClientIdentity, ClientRole};
use crate::{API_VERSION, ApiError, wire};

/// How long a workspace already running has to say it took the connection, and that it's ready.
const HANDSHAKE_TIME: Duration = Duration::from_secs(10);
/// How long a bridge has to reach its host and say who the workspace took the connection for.
const BRIDGE_TIME: Duration = Duration::from_secs(30);

/// How a connection says who it is.
#[derive(Clone)]
pub enum Handshake {
    /// With the profile's secret, as a client of the profile's private socket does (`endpoint.json`): it is the person,
    /// with a socket's rights.
    Secret {
        workspace_id: String,
        secret: String,
    },
    /// Already proved, on the way in, as a device's connection over HTTPS is by its `Authorization`: the workspace only
    /// says who it took the connection for.
    Proved {
        workspace_id: String,
        device_id: String,
    },
    /// Through a bridge to the workspace's socket, OpenSSH's or wsl.exe's (`connect-stdio`): the bridge signed in with
    /// the socket's authority on its side, and its first frame says who the workspace took the connection for, or that
    /// it refused it (`BridgeRejected`, with why).
    Bridged { workspace_id: String },
    /// Through a bridge that opened the way, the device having answered the workspace's challenge with its key on the
    /// way in (`connect-stdio --device-id`): the workspace says it took the connection for that device, as the person.
    Signed {
        workspace_id: String,
        device_id: String,
    },
    /// Nothing said: the stream is the person's by how it was made, as a pipe the app hands the runtime it starts.
    Trusted,
}

impl Handshake {
    /// How long the workspace has, unless the connection says otherwise (`Connection::open_within`), to take it and be
    /// ready. One already running answers at once, so ten seconds is long. The app opens its own stream as it starts
    /// the runtime, and a migration of the store can keep that runtime from being ready for minutes; since the app ends
    /// the stream if that launch dies, a trusted stream waits as long as the stream lasts.
    pub fn deadline(&self) -> Option<Duration> {
        match self {
            Handshake::Trusted => None,
            Handshake::Secret { .. } | Handshake::Proved { .. } => Some(HANDSHAKE_TIME),
            // As long as OpenSSH takes to reach the host and the bridge its workspace (`receiveSocketIdentity`).
            Handshake::Bridged { .. } => Some(BRIDGE_TIME),
            Handshake::Signed { .. } => Some(HANDSHAKE_TIME),
        }
    }
}

impl std::fmt::Debug for Handshake {
    /// Never the secret, which a log would otherwise keep.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Handshake::Secret { workspace_id, .. } => {
                write!(formatter, "Secret {{ workspace_id: {workspace_id:?} }}")
            }
            Handshake::Proved {
                workspace_id,
                device_id,
            } => {
                write!(
                    formatter,
                    "Proved {{ workspace_id: {workspace_id:?}, device_id: {device_id:?} }}"
                )
            }
            Handshake::Bridged { workspace_id } => {
                write!(formatter, "Bridged {{ workspace_id: {workspace_id:?} }}")
            }
            Handshake::Signed {
                workspace_id,
                device_id,
            } => write!(
                formatter,
                "Signed {{ workspace_id: {workspace_id:?}, device_id: {device_id:?} }}"
            ),
            Handshake::Trusted => formatter.write_str("Trusted"),
        }
    }
}

/// The workspace's answer to a Hello.
#[derive(Deserialize)]
struct Authenticated {
    #[serde(rename = "type")]
    kind: String,
    identity: ClientIdentity,
    #[serde(rename = "apiVersion")]
    api_version: i64,
}

/// Says who the connection is, and waits for the RPC server to be ready, until the deadline where there is one: who the
/// workspace took it for, where it said.
pub(crate) async fn shake<R, W>(
    reader: &mut R,
    writer: &mut W,
    handshake: &Handshake,
    deadline: Option<Duration>,
) -> Result<Option<ClientIdentity>, Box<ApiError>>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let shaking = async {
        let identity = match handshake {
            Handshake::Secret {
                workspace_id,
                secret,
            } => {
                let hello = json!({
                    "type": "Hello",
                    "protocol": 1,
                    "workspaceId": workspace_id,
                    "apiVersion": API_VERSION,
                    "auth": { "kind": "secret", "secret": secret },
                });
                let body = wire::encode_json(&hello)
                    .map_err(|error| ApiError::request_failed(error.to_string()))?;
                write_frame(writer, &body)
                    .await
                    .map_err(|_| ApiError::authentication_failed())?;
                let identity = authenticated(reader, workspace_id).await?;
                if identity.role != ClientRole::Socket {
                    return Err(ApiError::authentication_failed());
                }
                Some(identity)
            }
            Handshake::Proved {
                workspace_id,
                device_id,
            } => {
                let identity = authenticated(reader, workspace_id).await?;
                if identity.device_id != *device_id || identity.role != ClientRole::Socket {
                    return Err(ApiError::authentication_failed());
                }
                Some(identity)
            }
            Handshake::Bridged { workspace_id } => {
                let identity = bridged(reader, workspace_id).await?;
                if identity.role != ClientRole::Socket {
                    return Err(ApiError::authentication_failed());
                }
                Some(identity)
            }
            Handshake::Signed {
                workspace_id,
                device_id,
            } => {
                let identity = authenticated(reader, workspace_id).await?;
                if identity.device_id != *device_id || identity.role != ClientRole::PairedDevice {
                    return Err(owner_refused());
                }
                Some(identity)
            }
            Handshake::Trusted => None,
        };
        // The RPC server's ready, before it takes a request: one sent sooner may go unheard.
        match read_frame(reader, MAX_FRAME).await {
            Ok(Some(body)) if wire::decode_json(&body).ok() == Some(json!([0])) => Ok(identity),
            Ok(Some(_)) => Err(ApiError::request_failed(
                "the workspace said something else than that it was ready",
            )),
            _ => Err(ApiError::connection_closed()),
        }
    };
    let over_ssh = matches!(
        handshake,
        Handshake::Bridged { .. } | Handshake::Signed { .. }
    );
    let Some(deadline) = deadline else {
        return shaking.await;
    };
    shaking
        .or(async {
            async_io::Timer::after(deadline).await;
            if over_ssh {
                // Neither is paired by a code: what didn't come is the host, which OpenSSH or WSL may say more of.
                return Err(silent_host());
            }
            Err(ApiError::authentication_failed()
                .with_detail("the workspace didn't answer in time"))
        })
        .await
}

fn silent_host() -> Box<ApiError> {
    ApiError::new(
        "HostUnavailable",
        "The SSH host did not become ready. Check its service and SSH connection.",
    )
}

/// Reads a bridge's first frame: who the workspace took the connection for, or why the bridge refused it, as the
/// client's error (`bridgeProtocol.ts`).
async fn bridged<R: AsyncRead + Unpin>(
    reader: &mut R,
    workspace_id: &str,
) -> Result<ClientIdentity, Box<ApiError>> {
    let body = match read_frame(reader, AUTH_FRAME_LIMIT).await {
        Ok(Some(body)) => body,
        _ => {
            return Err(silent_host());
        }
    };
    let value: Value = wire::decode_json(&body).map_err(|_| ApiError::authentication_failed())?;
    if value.get("type").and_then(Value::as_str) == Some("BridgeRejected") {
        return Err(bridge_refusal(&value));
    }
    let answer: Authenticated =
        serde_json::from_value(value).map_err(|_| ApiError::authentication_failed())?;
    if answer.kind != "Authenticated" {
        return Err(ApiError::authentication_failed());
    }
    if answer.identity.workspace_id != workspace_id {
        return Err(ApiError::new(
            "HomeMismatch",
            "This server is running a different Althar workspace. Check its identity before reconnecting.",
        ));
    }
    if answer.api_version != API_VERSION {
        return Err(ApiError::version_mismatch(answer.api_version));
    }
    Ok(answer.identity)
}

/// What a bridge refused with (`BridgeRejected`), as the client's error: for another API version, which of the two to
/// update.
pub(crate) fn bridge_refusal(value: &Value) -> Box<ApiError> {
    let reason = value
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("HostUnavailable");
    if reason == "ApiVersionMismatch"
        && let Some(version) = value.get("apiVersion").and_then(Value::as_i64)
    {
        return ApiError::version_mismatch(version);
    }
    ApiError::new(
        reason,
        "The remote host refused this connection. Check its service, expected workspace and API version.",
    )
}

/// The workspace didn't take the window as its owner: it knows another key, none, or (a release from before) no owner.
pub(crate) fn owner_refused() -> Box<ApiError> {
    ApiError::new(
        "AuthenticationFailed",
        "This workspace did not take this window’s key as its owner’s.",
    )
}

/// Reads the workspace's answer, and checks it's of the workspace asked for and speaks this client's API.
async fn authenticated<R: AsyncRead + Unpin>(
    reader: &mut R,
    workspace_id: &str,
) -> Result<ClientIdentity, Box<ApiError>> {
    // A workspace that won't take the connection closes it, saying nothing.
    let body = match read_frame(reader, AUTH_FRAME_LIMIT).await {
        Ok(Some(body)) => body,
        _ => return Err(ApiError::authentication_failed()),
    };
    let value: Value = wire::decode_json(&body).map_err(|_| ApiError::authentication_failed())?;
    let answer: Authenticated =
        serde_json::from_value(value).map_err(|_| ApiError::authentication_failed())?;
    if answer.kind != "Authenticated" || answer.identity.workspace_id != workspace_id {
        return Err(ApiError::authentication_failed());
    }
    if answer.api_version != API_VERSION {
        return Err(ApiError::version_mismatch(answer.api_version));
    }
    Ok(answer.identity)
}
