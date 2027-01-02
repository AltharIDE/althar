//! The devices a workspace pairs, asked of it as it runs (apps/host/src/network/pairing.ts): a code for a new one, those it
//! has, and taking one's leave to come in.

use althar_rt_reach::encoded::{base64url, hex, unguessable};
use althar_wire::API_VERSION;
use ring::digest::{SHA256, digest};
use serde::Serialize;
use serde_json::{Value, json};

use super::configuration::{RelayRead, network_files, read_network};
use crate::client::{Client, ClientError};
use crate::config::error::{HostError, Hosted};
use crate::config::options::HostOptions;

/// Where a pairing link points: a page that opens Althar on the phone, or sends a phone without it to its store.
const PAIRING_PAGE: &str = "https://althar.ai/pair";

/// What went wrong, in the host's words: where nothing listens on its profile, it is the workspace's service that isn't running.
fn said(options: &HostOptions, error: ClientError) -> HostError {
    if error.not_listening {
        return HostError::invalid(format!(
            "The workspace isn’t running on this profile. Start it with systemctl --user start {}.service, then try again.",
            options.service_name
        ));
    }
    let words = error.message.unwrap_or_else(|| {
        "The host could not manage this connection device. Check its status and try again."
            .to_owned()
    });
    HostError::invalid(words)
}

/// Every refusal of these is one of what was asked.
fn as_asked(error: HostError) -> HostError {
    HostError::invalid(error.message)
}

fn command_id() -> Hosted<String> {
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|_| HostError::storage())?;
    Ok(format!("cmd_{}", hex(&random)))
}

/// A code that pairs one device, until it runs out.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub expires_at: i64,
    pub code: String,
    /// The link a phone's camera opens, to show as a QR.
    pub link: String,
}

/// Makes a code. Its token is made here, and the workspace has only its hash.
pub async fn issue_pairing(options: &HostOptions) -> Hosted<Invitation> {
    let network = read_network(&options.profile).await.map_err(as_asked)?;
    let network = network.ok_or_else(|| {
        HostError::invalid(
            "Configure direct HTTPS/WSS access and restart the host before creating a pairing code.",
        )
    })?;
    let files = network_files(options, network, RelayRead::Skip, 0).await;
    let files = files.map_err(as_asked)?;
    let failed = |error| said(options, error);
    let mut client = Client::of(&options.profile).await.map_err(failed)?;
    if client.network_fingerprint.as_deref() != Some(&files.fingerprint) {
        return Err(HostError::invalid(
            "Direct access settings have changed. Restart the host before creating a pairing code.",
        ));
    }
    let token = unguessable().map_err(|_| HostError::storage())?;
    let token_hash = hex(digest(&SHA256, token.as_bytes()).as_ref());
    let asked = json!({ "commandId": command_id()?, "tokenHash": token_hash });
    let invited = client.ask("IssueDevicePairing", asked).await;
    let invited = invited.map_err(failed)?;
    let unread = || said(options, ClientError::unread());
    let workspace_id = invited["homeId"].as_str().ok_or_else(unread)?.to_owned();
    let expires_at = invited["expiresAt"].as_i64().ok_or_else(unread)?;
    let mut code = json!({
        "protocol": 1,
        "homeId": workspace_id,
        "apiVersion": API_VERSION,
        "origin": files.config.origin,
        "tlsKeyPin": files.tls_key_pin,
        "tlsCertificate": files.tls_certificate,
        "token": token,
        "expiresAt": expires_at,
    });
    // Where the running workspace is reached through Althar's relay, as it says itself.
    if !client.info["relays"].is_null() {
        code["relays"] = client.info["relays"].take();
    }
    let body = base64url(code.to_string().as_bytes());
    Ok(Invitation {
        workspace_id,
        expires_at,
        code: format!("althar-pairing1.{body}"),
        // After the #, so the page's server never sees it.
        link: format!("{PAIRING_PAGE}#1.{body}"),
    })
}

/// A page of the devices that connect, as the workspace lists them.
pub async fn list_devices(options: &HostOptions) -> Hosted<Value> {
    let failed = |error| said(options, error);
    let mut client = Client::of(&options.profile).await.map_err(failed)?;
    let mut asked = json!({ "limit": 100 });
    if let Some(after) = &options.device_after {
        asked["after"] = after.as_str().into();
    }
    let listed = client.ask("ListClientDevices", asked).await;
    listed.map_err(failed)
}

/// A page of them as its operator reads it.
pub fn devices_said(page: &Value) -> String {
    let text = |of: &Value, name: &str| of[name].as_str().unwrap_or_default().to_owned();
    let clients = page["clients"].as_array().into_iter().flatten();
    let lines: Vec<String> = clients
        .map(|device| {
            let stands = if device["revokedAt"].is_null() {
                "active"
            } else {
                "revoked"
            };
            let [id, name, role] = ["deviceId", "name", "role"].map(|name| text(device, name));
            format!("{id}  {name}  {role}  {stands}")
        })
        .collect();
    let next = page["next"].as_str();
    let next = next.map(|next| format!("\nMore devices: run devices --after {next}"));
    lines.join("\n") + &next.unwrap_or_default()
}

/// Takes a device's leave to come in: its connections close, and nothing more of it is taken.
pub async fn revoke_device(options: &HostOptions) -> Hosted<()> {
    let failed = |error| said(options, error);
    let mut client = Client::of(&options.profile).await.map_err(failed)?;
    let device_id = options.revoke_device_id.as_deref().unwrap_or_default();
    let asked = json!({ "commandId": command_id()?, "deviceId": device_id });
    let revoked = client.ask("RevokeConnectionDevice", asked).await;
    revoked.map(drop).map_err(failed)
}
