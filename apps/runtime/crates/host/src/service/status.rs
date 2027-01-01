//! Whether the workspace of a profile is up (apps/host/src/service/status.ts), asked of its private API as its operator: it is
//! once it says which workspace it is. What its endpoint holds is never said, whatever is wrong with it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_kit::files::existing_directory;
use althar_wire::API_VERSION;
use serde::Serialize;
#[cfg(unix)]
use serde_json::{Value, json};

#[cfg(unix)]
use crate::client::Asking;
use crate::client::Endpoint;
use crate::config::error::{Code, HostError, Hosted};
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

/// How the workspace is reached, where its folders and its endpoint are as it leaves them.
fn endpoint_of(profile: &Path) -> Hosted<Option<Endpoint>> {
    let folder = existing_directory(profile)?.join("api");
    existing_directory(&folder)?;
    let kept = read(&folder.join("endpoint.json"), 16_384)?;
    let kept = kept.and_then(|kept| Endpoint::parse(&kept));
    Ok(kept.filter(|endpoint| endpoint.api_version == API_VERSION))
}

#[cfg(unix)]
async fn asked(endpoint: Endpoint, project_id: Option<&str>) -> Hosted<HostStatus> {
    let stream = tokio::net::UnixStream::connect(&endpoint.address).await;
    let stream = stream.map_err(|_| unavailable())?;
    let asking = Asking::begin(stream, &endpoint).await;
    let mut asking = asking.map_err(|_| unavailable())?;
    let info = asking.ask("GetConnectionInfo", json!({})).await;
    let info = info.map_err(|_| unavailable())?;
    let identity = &info["identity"];
    if identity["workspaceId"] != endpoint.workspace_id.as_str() || identity["role"] != "socket" {
        return Err(unavailable());
    }
    if let Some(project_id) = project_id {
        let listed = asking.ask("ListProjects", Value::Null).await;
        let listed = listed.map_err(|_| unavailable())?;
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
    let endpoint = on_disk(move || endpoint_of(&profile)).await;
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
