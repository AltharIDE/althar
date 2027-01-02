//! The host as a client of its own workspace, over the profile's private API (packages/transport-node/src/client): its
//! operator's commands, and the bridge a window over SSH comes in by. What its endpoint holds, its secret above all, is never
//! said, whatever is wrong with it. It starts no runtime and opens no store.

use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_kit::errors::ErrorCode;
use althar_protocol::frames::{AUTH_FRAME_LIMIT, MAX_FRAME, read_frame, write_frame};
use althar_rt_api::errors::coded;
use althar_wire::{API_VERSION, wire};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::config::options::{is_hex, is_id};
use crate::config::private::on_disk;

/// How long a workspace has to take a client, and to say which it is.
const WITHIN: Duration = Duration::from_secs(10);
/// How long an endpoint's file may be.
const MOST: usize = 16_384;

#[cfg(unix)]
pub type Stream = tokio::net::UnixStream;
/// No host runs there: one the rest is checked with.
#[cfg(not(unix))]
pub type Stream = tokio::io::DuplexStream;

/// Why the workspace isn't reached, or doesn't do what it is asked.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}", .message.as_deref().unwrap_or("The workspace's private connection failed"))]
pub struct ClientError {
    /// Its reason as the bridge sends it on, where it has one of the transport's.
    pub reason: Option<&'static str>,
    /// In words for whoever asked; none where there are none fit for them.
    pub message: Option<String>,
    /// Nothing listens on the profile.
    pub not_listening: bool,
}

impl ClientError {
    fn transport(reason: &'static str, message: impl Into<String>) -> Self {
        Self {
            reason: Some(reason),
            message: Some(message.into()),
            not_listening: false,
        }
    }

    /// As the workspace itself, or its contract, words it.
    fn said(message: impl Into<String>) -> Self {
        Self {
            reason: None,
            message: Some(message.into()),
            not_listening: false,
        }
    }

    /// What the workspace said doesn't read.
    pub(crate) fn unread() -> Self {
        Self::lost()
    }

    fn lost() -> Self {
        Self {
            reason: None,
            message: None,
            not_listening: false,
        }
    }

    /// The window speaks another version of the API than this host.
    pub(crate) fn another_version() -> Self {
        let words = "The requested API version is incompatible.";
        Self::transport("ApiVersionMismatch", words)
    }

    fn version(runtime_version: i64) -> Self {
        let code = ErrorCode::ApiVersionMismatch {
            runtime_version,
            client_version: Some(API_VERSION),
        };
        Self::transport("ApiVersionMismatch", coded(&code).message)
    }
}

type Reached<T> = Result<T, ClientError>;

fn unsafe_endpoint() -> ClientError {
    let words =
        "The private API descriptor is missing or unsafe. Check the profile and host service.";
    ClientError::transport("UnsafeEndpoint", words)
}

/// Nothing listens: no descriptor says so, as does one a crashed launch left, whose socket is gone.
fn not_listening(reason: &'static str) -> ClientError {
    let place = if cfg!(target_os = "macos") {
        "this Mac"
    } else if cfg!(windows) {
        "this PC"
    } else {
        "this computer"
    };
    let words = format!(
        "Althar isn’t open on this profile, or doesn’t let the command line in. Open Althar, and if it’s open, turn on Let the command line reach Althar in Settings › Work on {place}. On a server, start the workspace’s service."
    );
    ClientError {
        not_listening: true,
        ..ClientError::transport(reason, words)
    }
}

fn unauthenticated() -> ClientError {
    ClientError::said(
        "This connection could not authenticate. Check the workspace and pair the device again.",
    )
}

fn closed() -> ClientError {
    ClientError::said(coded(&ErrorCode::ConnectionClosed).message)
}

/// How a workspace is reached, as its profile says while it is up.
pub struct Endpoint {
    pub workspace_id: String,
    pub api_version: i64,
    pub address: String,
    pub(crate) secret: String,
    /// The settings its devices reach it by, as it started with them.
    pub network_fingerprint: Option<String>,
}

impl std::fmt::Debug for Endpoint {
    /// Never the secret, which a log would otherwise keep.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Endpoint({})", self.workspace_id)
    }
}

impl Endpoint {
    pub(crate) fn parse(kept: &[u8]) -> Option<Self> {
        let kept: Value = serde_json::from_slice(kept).ok()?;
        let text = |name: &str| kept[name].as_str().map(str::to_owned);
        let fingerprint = match &kept["networkFingerprint"] {
            Value::Null => None,
            said => Some(said.as_str().filter(|said| is_hex(said, 64))?.to_owned()),
        };
        if kept["protocol"] != 1 {
            return None;
        }
        Some(Self {
            workspace_id: text("homeId").filter(|id| is_id(id, "home"))?,
            api_version: kept["apiVersion"].as_i64()?,
            address: text("address")
                .filter(|at| Path::new(at).is_absolute() && !at.contains('\0'))?,
            secret: text("secret").filter(|secret| is_hex(secret, 64))?,
            network_fingerprint: fingerprint,
        })
    }

    /// As a client of any kind reads it: from folders and a file that are this account's alone, by that one name.
    fn read(profile: &Path, expected: Option<&str>) -> Reached<Self> {
        if !profile.is_absolute() {
            return Err(unsafe_endpoint());
        }
        let folder = profile.join("api");
        // A profile that isn't there is one mistyped, not one nothing listens on.
        if !private::is_own_folder(profile, 0o022).unwrap_or(false) {
            return Err(unsafe_endpoint());
        }
        let missing = |error: std::io::Error| match error.kind() {
            std::io::ErrorKind::NotFound => not_listening("UnsafeEndpoint"),
            _ => unsafe_endpoint(),
        };
        if !private::is_own_folder(&folder, 0o077).map_err(missing)? {
            return Err(unsafe_endpoint());
        }
        let kept = althar_kit::files::read_alone(&folder.join("endpoint.json"), MOST);
        let kept = kept.map_err(|_| unsafe_endpoint())?;
        let kept = kept.ok_or_else(|| not_listening("UnsafeEndpoint"))?;
        let endpoint = Self::parse(&kept).ok_or_else(unsafe_endpoint)?;
        if endpoint.api_version != API_VERSION {
            return Err(ClientError::version(endpoint.api_version));
        }
        if expected.is_some_and(|expected| expected != endpoint.workspace_id) {
            return Err(ClientError::transport(
                "HomeMismatch",
                "This profile belongs to a different Althar workspace. Check its identity before reconnecting.",
            ));
        }
        Ok(endpoint)
    }
}

mod private {
    use std::path::Path;

    /// Whether a folder is this account's own, and nobody else may do with it what `mask` says.
    #[cfg(unix)]
    pub fn is_own_folder(path: &Path, mask: u32) -> std::io::Result<bool> {
        use std::os::unix::fs::MetadataExt as _;
        let found = std::fs::symlink_metadata(path)?;
        let own = found.uid() == rustix::process::getuid().as_raw();
        Ok(found.is_dir() && own && found.mode() & mask == 0)
    }

    #[cfg(not(unix))]
    pub fn is_own_folder(path: &Path, _: u32) -> std::io::Result<bool> {
        Ok(std::fs::symlink_metadata(path)?.is_dir())
    }
}

#[cfg(unix)]
async fn reached(address: &str) -> Reached<Stream> {
    use std::io::ErrorKind::{ConnectionRefused, NotFound};
    let reached = Stream::connect(address).await;
    reached.map_err(|error| match error.kind() {
        NotFound | ConnectionRefused => not_listening("HostUnavailable"),
        _ => ClientError::said("Althar could not open its private API connection."),
    })
}

#[cfg(not(unix))]
async fn reached(_: &str) -> Reached<Stream> {
    Err(not_listening("HostUnavailable"))
}

/// The profile's private socket, opened, before anything is said on it: for a client that signs in itself.
pub async fn open_socket(profile: &str, expected: Option<&str>) -> Reached<(Stream, Endpoint)> {
    let (profile, expected) = (PathBuf::from(profile), expected.map(str::to_owned));
    let endpoint = on_disk(move || Endpoint::read(&profile, expected.as_deref())).await?;
    Ok((reached(&endpoint.address).await?, endpoint))
}

/// A connection the workspace took for its operator's, on which one thing is asked after another.
pub struct Asking<S> {
    pub stream: S,
    /// Who the workspace took it for.
    pub identity: Value,
    asked: u64,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Asking<S> {
    /// Says who it is, by the socket's secret, and hears that it was taken for the workspace's own socket.
    pub async fn begin(stream: S, endpoint: &Endpoint) -> Reached<Self> {
        let mut asking = Self {
            stream,
            identity: Value::Null,
            asked: 0,
        };
        let signing = async {
            let hello = json!({
                "type": "Hello",
                "protocol": 1,
                "workspaceId": endpoint.workspace_id,
                "apiVersion": API_VERSION,
                "auth": { "kind": "secret", "secret": endpoint.secret },
            });
            asking.say(&hello).await?;
            let mut taken = asking.hear(AUTH_FRAME_LIMIT).await?;
            let identity = taken["identity"].take();
            let is_ours = taken["type"] == "Authenticated"
                && taken["apiVersion"] == API_VERSION
                && identity["workspaceId"] == endpoint.workspace_id.as_str()
                && identity["role"] == "socket";
            is_ours.then_some(identity).ok_or_else(unauthenticated)
        };
        let signed = tokio::time::timeout(WITHIN, signing).await;
        asking.identity = signed.map_err(|_| unauthenticated())??;
        Ok(asking)
    }

    async fn say(&mut self, message: &Value) -> Reached<()> {
        let body = wire::encode_json(message).map_err(|_| ClientError::lost())?;
        let said = write_frame(&mut self.stream, &body).await;
        said.map_err(|_| closed())
    }

    async fn hear(&mut self, most: usize) -> Reached<Value> {
        let body = read_frame(&mut self.stream, most).await;
        let body = body.ok().flatten().ok_or_else(closed)?;
        wire::decode_json(&body).map_err(|_| closed())
    }

    /// Makes a call, and waits for its answer.
    pub async fn ask(&mut self, tag: &str, payload: Value) -> Reached<Value> {
        self.asked += 1;
        let headers = [["x-althar-api-version", &API_VERSION.to_string()]];
        let request = json!({
            "_tag": "Request",
            "id": self.asked,
            "tag": tag,
            "payload": payload,
            "headers": headers,
        });
        self.say(&json!([0, request]))
            .await
            .map_err(|_| ClientError::lost())?;
        loop {
            // What else the workspace says meanwhile, as that it is there, is no answer.
            let mut said = self
                .hear(MAX_FRAME)
                .await
                .map_err(|_| ClientError::lost())?;
            let Some(exit) = said.get_mut(1).and_then(|said| said.get_mut("exit")) else {
                continue;
            };
            if exit["_tag"] == "Success" {
                return Ok(exit["value"].take());
            }
            let error = &exit["cause"][0]["error"];
            let words = error["message"].as_str();
            return Err(words.map_or_else(ClientError::lost, ClientError::said));
        }
    }
}

/// The workspace's API, once it said which it is, for its operator's commands.
pub struct Client {
    asking: Asking<Stream>,
    /// What it says of itself (`GetConnectionInfo`).
    pub info: Value,
    pub network_fingerprint: Option<String>,
}

impl Client {
    /// Reaches the workspace of `profile`.
    pub async fn of(profile: &str) -> Reached<Self> {
        let (stream, endpoint) = open_socket(profile, None).await?;
        let mut asking = Asking::begin(stream, &endpoint).await?;
        let said = tokio::time::timeout(WITHIN, asking.ask("GetConnectionInfo", json!({}))).await;
        let info = said.map_err(|_| {
            let words = "The authenticated workspace did not answer its API identity check.";
            ClientError::transport("HostUnavailable", words)
        })??;
        let of = |from: &Value, name: &str| from[name].as_str().map(str::to_owned);
        let same = ["workspaceId", "actorId", "deviceId", "role"]
            .iter()
            .all(|name| {
                let here = of(&asking.identity, name);
                here.is_some() && here == of(&info["identity"], name)
            });
        if !same {
            let words = "The API endpoint changed its authenticated identity.";
            return Err(ClientError::transport("AuthenticationFailed", words));
        }
        match info["apiVersion"].as_i64() {
            Some(API_VERSION) => {}
            other => return Err(ClientError::version(other.unwrap_or_default())),
        }
        if of(&info["positions"], "workspaceId").as_deref() != Some(&endpoint.workspace_id) {
            let words = "The API endpoint returned history from another workspace.";
            return Err(ClientError::transport("HomeMismatch", words));
        }
        Ok(Self {
            asking,
            info,
            network_fingerprint: endpoint.network_fingerprint,
        })
    }

    /// Makes a call. One the workspace says it doesn't have, as of a newer release, is refused before it goes.
    pub async fn ask(&mut self, tag: &str, payload: Value) -> Reached<Value> {
        let has = self.info["has"].as_array();
        if has.is_some_and(|has| !has.iter().any(|call| call == tag)) {
            let code = ErrorCode::WorkspaceLacks {
                call: tag.to_owned(),
            };
            return Err(ClientError::said(coded(&code).message));
        }
        self.asking.ask(tag, payload).await
    }
}
