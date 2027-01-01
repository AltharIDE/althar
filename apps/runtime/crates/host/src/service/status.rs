//! Whether the workspace of a profile is up (apps/host/src/service/status.ts), asked of its private API as its operator: it is
//! once it says which workspace it is. What its endpoint holds is never said, whatever is wrong with it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_kit::files::existing_directory;
use althar_protocol::frames::{AUTH_FRAME_LIMIT, MAX_FRAME, read_frame, write_frame};
use althar_wire::{API_VERSION, wire};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::config::error::{Code, HostError, Hosted};
use crate::config::options::{is_hex, is_id};
use crate::config::private::{on_disk, read};

/// How long a workspace has to answer, and how long to come up where it is waited for, looked at this often.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);
const UP_WITHIN: Duration = Duration::from_secs(30);
const AGAIN: Duration = Duration::from_millis(200);
const TIMES: usize = 150;

/// A workspace that is up, as its operator reads it: its id under the name it had first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HostStatus {
    pub state: &'static str,
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    #[serde(rename = "hostDeviceId")]
    pub host_device_id: String,
    #[serde(rename = "apiVersion")]
    pub api_version: i64,
    pub version: String,
}

fn unavailable() -> HostError {
    HostError::new(
        Code::HostUnavailable,
        "This workspace is not ready or its private API is unavailable. Check the host service and its journal.",
    )
}

/// How the workspace is reached, as the profile says while it is up.
#[cfg_attr(not(unix), allow(dead_code))]
struct Endpoint {
    workspace_id: String,
    address: String,
    secret: String,
}

impl Endpoint {
    fn of(profile: &Path) -> Hosted<Option<Self>> {
        let folder = existing_directory(profile)?.join("api");
        existing_directory(&folder)?;
        let kept = read(&folder.join("endpoint.json"), 16_384)?;
        Ok(kept.and_then(|kept| Self::read(&kept)))
    }

    fn read(kept: &[u8]) -> Option<Self> {
        let kept: Value = serde_json::from_slice(kept).ok()?;
        let text = |name: &str| kept[name].as_str().map(str::to_owned);
        let read = Self {
            workspace_id: text("homeId").filter(|id| is_id(id, "home"))?,
            address: text("address").filter(|at| Path::new(at).is_absolute())?,
            secret: text("secret").filter(|secret| is_hex(secret, 64))?,
        };
        let fingerprint = &kept["networkFingerprint"];
        let whole = kept["protocol"] == 1
            && kept["apiVersion"] == API_VERSION
            && (fingerprint.is_null() || fingerprint.as_str().is_some_and(|said| is_hex(said, 64)));
        whole.then_some(read)
    }
}

/// What is asked over the private API, one thing after another.
#[cfg_attr(not(unix), allow(dead_code))]
struct Asking<S> {
    stream: S,
    asked: u64,
}

#[cfg_attr(not(unix), allow(dead_code))]
impl<S: AsyncRead + AsyncWrite + Unpin> Asking<S> {
    /// Says who it is, by the socket's secret: none where it isn't taken for the workspace's own operator.
    async fn begin(stream: S, endpoint: &Endpoint) -> Option<Self> {
        let mut asking = Self { stream, asked: 0 };
        let auth = json!({ "kind": "secret", "secret": endpoint.secret });
        asking
            .say(&json!({
                "type": "Hello",
                "protocol": 1,
                "workspaceId": endpoint.workspace_id,
                "apiVersion": API_VERSION,
                "auth": auth,
            }))
            .await?;
        let taken = asking.hear(AUTH_FRAME_LIMIT).await?;
        let taken = taken["type"] == "Authenticated"
            && taken["apiVersion"] == API_VERSION
            && taken["identity"]["workspaceId"] == endpoint.workspace_id.as_str()
            && taken["identity"]["role"] == "socket";
        taken.then_some(asking)
    }

    async fn say(&mut self, message: &Value) -> Option<()> {
        let body = wire::encode_json(message).ok()?;
        write_frame(&mut self.stream, &body).await.ok()
    }

    async fn hear(&mut self, most: usize) -> Option<Value> {
        let body = read_frame(&mut self.stream, most).await.ok()??;
        wire::decode_json(&body).ok()
    }

    /// What a call with nothing to say answers; none where it fails.
    async fn ask(&mut self, tag: &str) -> Option<Value> {
        self.asked += 1;
        let headers = [["x-althar-api-version", &API_VERSION.to_string()]];
        let request = json!({
            "_tag": "Request",
            "id": self.asked,
            "tag": tag,
            "payload": {},
            "headers": headers,
        });
        self.say(&json!([0, request])).await?;
        loop {
            // What else the workspace says meanwhile, as that it is there, is no answer.
            let mut said = self.hear(MAX_FRAME).await?;
            if let Some(exit) = said.get_mut(1).and_then(|said| said.get_mut("exit")) {
                return (exit["_tag"] == "Success").then(|| exit["value"].take());
            }
        }
    }
}

#[cfg(unix)]
async fn asked(endpoint: Endpoint, project_id: Option<&str>) -> Hosted<HostStatus> {
    let stream = tokio::net::UnixStream::connect(&endpoint.address).await;
    let stream = stream.map_err(|_| unavailable())?;
    let asking = Asking::begin(stream, &endpoint).await;
    let mut asking = asking.ok_or_else(unavailable)?;
    let info = asking.ask("GetConnectionInfo").await;
    let info = info.ok_or_else(unavailable)?;
    let identity = &info["identity"];
    if identity["workspaceId"] != endpoint.workspace_id.as_str() || identity["role"] != "socket" {
        return Err(unavailable());
    }
    if let Some(project_id) = project_id {
        let listed = asking.ask("ListProjects").await.ok_or_else(unavailable)?;
        let projects = listed["projects"].as_array().ok_or_else(unavailable)?;
        if !projects.iter().any(|project| project["id"] == project_id) {
            return Err(HostError::invalid(
                "Choose a project registered on this workspace",
            ));
        }
    }
    let text = |name: &str| info[name].as_str().map(str::to_owned);
    Ok(HostStatus {
        state: "ready",
        workspace_id: endpoint.workspace_id,
        host_device_id: text("hostDeviceId").ok_or_else(unavailable)?,
        api_version: info["apiVersion"].as_i64().ok_or_else(unavailable)?,
        version: text("appVersion").ok_or_else(unavailable)?,
    })
}

#[cfg(not(unix))]
async fn asked(_: Endpoint, _: Option<&str>) -> Hosted<HostStatus> {
    Err(unavailable())
}

async fn attempt(profile: PathBuf, project_id: Option<&str>) -> Hosted<HostStatus> {
    let endpoint = on_disk(move || Endpoint::of(&profile)).await;
    let endpoint = endpoint.map_err(|error| match error.code {
        Code::UnsafePermissions => error,
        _ => unavailable(),
    })?;
    asked(endpoint.ok_or_else(unavailable)?, project_id).await
}

/// The workspace of `profile`, where it is up; waited for, where it is `wait`ed for. `project_id` is one it must have.
pub async fn host_status(
    profile: &str,
    wait: bool,
    project_id: Option<&str>,
) -> Hosted<HostStatus> {
    let attempts = async {
        let mut left = if wait { TIMES } else { 1 };
        loop {
            left -= 1;
            match attempt(profile.into(), project_id).await {
                Err(error) if error.code == Code::HostUnavailable && left > 0 => {
                    tokio::time::sleep(AGAIN).await;
                }
                done => return done,
            }
        }
    };
    let within = if wait { UP_WITHIN } else { ANSWERS_WITHIN };
    let done = tokio::time::timeout(within, attempts).await;
    done.unwrap_or_else(|_| Err(unavailable()))
}
