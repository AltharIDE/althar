//! The person's window made the workspace's owner (apps/host/src/network/owner.ts; docs/decisions/foundations.md, "A paired
//! window is the person on its workspace"), as the window runs it over SSH once it installed or updated the workspace. Its
//! key is enrolled with the workspace's service stopped: no agent runs, and nothing but this has the store, which the store's
//! own lock holds. The service starts again after. A window that is the owner already, or one the workspace refuses, is told
//! so by the running workspace, with nothing stopped.

use std::path::Path;

use althar_kit::clock::SystemClock;
use althar_record::{OpenError, Options};
use althar_rt_reach::owner::{EnrollError, OwnerRefusedWhy, enroll_stopped};
use serde::Serialize;
use serde_json::{Value, json};

use crate::client::{Client, ClientError};
use crate::config::configuration::configured_home;
use crate::config::error::{Code, HostError, Hosted};
use crate::config::options::HostOptions;
use crate::config::private::on_disk;
use crate::service::systemd;

const OWNED: &str =
    "This workspace has an owner already: another window’s key. It stays this window’s socket.";
const TAKEN: &str =
    "This key is another device’s here, or one taken away. The window keeps its socket.";

/// The workspace, its owner's device, and whether that is new.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Claimed {
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub device_id: String,
    pub enrolled: bool,
}

fn unset() -> HostError {
    let words = "This profile holds no workspace yet. Set it up first.";
    HostError::new(Code::NotInitialized, words)
}

/// A running workspace, and every device it lists.
struct Running {
    workspace_id: String,
    devices: Vec<Value>,
}

/// The running workspace's devices, through its private socket; none where it isn't running.
async fn devices_now(profile: &str) -> Hosted<Option<Running>> {
    let listing = async {
        let mut client = Client::of(profile).await?;
        let (mut devices, mut after) = (Vec::new(), Value::Null);
        loop {
            let mut asked = json!({ "limit": 100 });
            if !after.is_null() {
                asked["after"] = after;
            }
            let mut page = client.ask("ListClientDevices", asked).await?;
            let Value::Array(listed) = page["clients"].take() else {
                return Err(ClientError::unread());
            };
            devices.extend(listed);
            after = page["next"].take();
            if after.is_null() {
                break;
            }
        }
        let workspace_id = client.info["identity"]["workspaceId"].as_str();
        let workspace_id = workspace_id.ok_or_else(ClientError::unread)?.to_owned();
        Ok(Running {
            workspace_id,
            devices,
        })
    };
    match listing.await {
        Ok(running) => Ok(Some(running)),
        Err(error) if error.not_listening => Ok(None),
        Err(_) => Err(HostError::invalid(
            "The running workspace couldn’t list its devices. Check its status, then try again.",
        )),
    }
}

/// Why the store refused the owner, in the host's words.
fn refused(error: &EnrollError) -> HostError {
    match error {
        EnrollError::Refused(OwnerRefusedWhy::Owned) => HostError::invalid(OWNED),
        EnrollError::Refused(OwnerRefusedWhy::KeyTaken) => HostError::invalid(TAKEN),
        EnrollError::Refused(OwnerRefusedWhy::Unset) => unset(),
        EnrollError::Refused(OwnerRefusedWhy::BadKey) => HostError::invalid(
            "That isn’t a window’s key: an Ed25519 public key, with its computer’s name.",
        ),
        EnrollError::Open(OpenError::DatabaseInUse { .. }) => HostError::new(
            Code::ServiceUnavailable,
            "Something else has the workspace open. Stop its service, then try again.",
        ),
        EnrollError::Open(OpenError::DatabaseInMaintenance { .. }) => HostError::new(
            Code::UpdateBusy,
            "An update holds the workspace. Try again once it is done.",
        ),
        EnrollError::Open(_) | EnrollError::Reach(_) => HostError::new(
            Code::StorageUnavailable,
            "The workspace’s store couldn’t be opened to enroll its owner.",
        ),
    }
}

/// Makes a window the workspace's owner, by its key. `service` is the one the workspace runs as.
pub async fn claim_owner(options: &HostOptions, service: &str) -> Hosted<Claimed> {
    let owner = (options.owner.as_ref())
        .ok_or_else(|| HostError::invalid("claim-owner requires --owner-key and --owner-name."))?;
    let configured = configured_home(options, false).await?;
    let profile = Path::new(&configured.profile);
    let (database, backups) = (profile.join("althar.sqlite"), profile.join("backups"));
    // A profile with no store has no workspace to own: opening one would make it.
    let at = database.clone();
    if !on_disk(move || std::fs::metadata(at).is_ok_and(|file| file.is_file())).await {
        return Err(unset());
    }
    if let Some(running) = devices_now(&configured.profile).await? {
        let is_owner =
            |device: &&Value| device["role"] == "paired_device" && device["revokedAt"].is_null();
        let mut devices = running.devices.iter();
        let same = devices.find(|device| device["publicKey"] == owner.public_key.as_str());
        if let Some(same) = same {
            let device_id = same["deviceId"].as_str().filter(|_| is_owner(&same));
            let device_id = device_id.ok_or_else(|| HostError::invalid(TAKEN))?;
            return Ok(Claimed {
                workspace_id: running.workspace_id,
                device_id: device_id.to_owned(),
                enrolled: false,
            });
        }
        if running.devices.iter().any(|device| is_owner(&device)) {
            return Err(HostError::invalid(OWNED));
        }
    }
    let unavailable = |words: String| HostError::new(Code::ServiceUnavailable, words);
    let was_active = systemd::is_active(service).await;
    if was_active {
        let stopped = systemd::stop(service).await;
        stopped.map_err(|_| {
            unavailable(format!("The workspace’s service, {service}, didn’t stop."))
        })?;
    }
    let store = Options::file(database).backups(backups);
    let (name, key) = (&owner.name, &owner.public_key);
    let enrolled = enroll_stopped(store, SystemClock::shared(), name, key).await;
    // Started again whatever the enrollment came to; the command fails where it doesn't start.
    if was_active {
        let started = systemd::start(service).await;
        started.map_err(|_| {
            unavailable(format!(
                "The workspace’s service, {service}, didn’t start again. Start it with systemctl --user start {service}.service."
            ))
        })?;
    }
    let enrolled = enrolled.map_err(|error| refused(&error))?;
    Ok(Claimed {
        workspace_id: enrolled.workspace_id,
        device_id: enrolled.device_id,
        enrolled: enrolled.enrolled,
    })
}
