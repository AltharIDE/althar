//! The workspace's own listener, as its operator sets it up (apps/host/src/network/network.ts): `network.json` in its profile
//! names the address devices are told, where it listens, and its certificate and key, which stay the operator's own files.
//! Each is read and checked as it is set up, as a pairing code is made, and as the workspace starts.

use std::net::IpAddr;
use std::path::{Path, PathBuf};

use althar_kit::files::write_private;
use althar_rt_reach::approvals::security_keys::installed::{self, Installed};
use althar_rt_reach::certificates::{Served, der_of, is_widely_taken, key_pin};
use althar_rt_reach::network::https_origin;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{SHA256, digest};
use serde::Serialize;
use serde_json::{Value, json};

use super::relay::{RelayFiles, relay_files};
use crate::config::error::{HostError, Hosted};
use crate::config::options::{HostOptions, Network};
use crate::config::private::{is_inside, on_disk, read};

const MOST: usize = 16 * 1024;
const MOST_PEM: usize = 64 * 1024;
/// The longest a certificate a pairing code carries is (`TLS_CERTIFICATE_MAX_BYTES`).
const MOST_CERTIFICATE: usize = 4096;

fn invalid() -> HostError {
    HostError::invalid(
        "Configure an HTTPS origin, IP listen address, port and matching private TLS certificate/key files outside project folders.",
    )
}

fn parsed(kept: &[u8]) -> Hosted<Option<Network>> {
    let said: Value = serde_json::from_slice(kept).map_err(|_| invalid())?;
    if said["version"] == 1 && said["disabled"] == true {
        return Ok(None);
    }
    let network: Network = serde_json::from_value(said).map_err(|_| invalid())?;
    (network.version == 1 && network.port > 0)
        .then_some(Some(network))
        .ok_or_else(invalid)
}

/// What is set up; none where nothing is, or it was turned off.
pub async fn read_network(profile: &str) -> Hosted<Option<Network>> {
    let path = Path::new(profile).join("network.json");
    on_disk(move || read(&path, MOST)?.map_or(Ok(None), |kept| parsed(&kept))).await
}

/// How the relay's file is read beside the listener's: as it is set up, refusing a pass that has ended; as the workspace starts,
/// when one that has ended waits for its renewal; or not at all, where only the listener's settings matter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayRead {
    Check,
    Load,
    Skip,
}

/// What the configuration names, read and checked.
pub struct NetworkFiles {
    /// The configuration, its origin said the one way it can be.
    pub config: Network,
    pub address: IpAddr,
    pub served: Served,
    pub approval_keys: Option<Installed>,
    /// The key's pin, and the certificate, in base64url, as a pairing code has clients trust them.
    pub tls_key_pin: String,
    pub tls_certificate: String,
    /// What tells these settings from others, as a workspace that runs with them says.
    pub fingerprint: String,
    pub relay: Option<RelayFiles>,
}

impl std::fmt::Debug for NetworkFiles {
    /// Never the key.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "NetworkFiles({:?})", self.config)
    }
}

/// Reads them for a host's `options`, at `now`.
pub async fn network_files(
    options: &HostOptions,
    given: Network,
    relay: RelayRead,
    now: i64,
) -> Hosted<NetworkFiles> {
    let (profile, worktrees) = (
        PathBuf::from(&options.profile),
        PathBuf::from(&options.worktrees),
    );
    on_disk(move || {
        let files = tls_files(&profile, &worktrees, given)?;
        let named = files.config.relay.as_deref();
        let Some(path) = named.filter(|_| relay != RelayRead::Skip) else {
            return Ok(files);
        };
        let now = (relay == RelayRead::Check).then_some(now);
        let read = relay_files(&profile, &worktrees, path, now)?;
        Ok(NetworkFiles {
            relay: Some(read),
            ..files
        })
    })
    .await
}

fn tls_files(profile: &Path, worktrees: &Path, given: Network) -> Hosted<NetworkFiles> {
    let origin = https_origin(&given.origin).ok_or_else(invalid)?;
    let origin = origin.origin().ascii_serialization();
    let installed = given.approval_keys.as_deref().map(|path| {
        let read = installed::read(Path::new(path), &origin);
        read.map_err(|refused| HostError::invalid(refused.to_string()))
    });
    let approval_keys = installed.transpose()?;
    let address: IpAddr = given.address.parse().map_err(|_| invalid())?;
    let (certificate, key) = (Path::new(&given.certificate), Path::new(&given.key));
    if !certificate.is_absolute() || !key.is_absolute() {
        return Err(invalid());
    }
    let real = |path: &Path| std::fs::canonicalize(path).map_err(|_| invalid());
    let at = real(key)?;
    // What a task's agent may write, or the workspace backs up, holds no key of its operator's.
    if is_inside(&real(profile)?, &at) || is_inside(&real(worktrees)?, &at) {
        return Err(invalid());
    }
    let pem = |path: &Path| read(path, MOST_PEM)?.ok_or_else(invalid);
    let served = Served {
        certificate: pem(certificate)?,
        key: pem(key)?,
        authority: None,
    };
    let der = der_of(&served.certificate).map_err(|_| invalid())?;
    if !is_widely_taken(&der).map_err(|_| invalid())? {
        return Err(HostError::invalid(
            "Use an RSA or ECDSA TLS certificate for desktop compatibility.",
        ));
    }
    if der.len() > MOST_CERTIFICATE {
        return Err(HostError::invalid(
            "Use a TLS leaf certificate of at most 4 KiB for pairing.",
        ));
    }
    if !served.is_whole() {
        return Err(invalid());
    }
    let tls_certificate = URL_SAFE_NO_PAD.encode(&der);
    let settings = json!([origin, given.address, given.port, tls_certificate]).to_string();
    let fingerprint = digest(&SHA256, settings.as_bytes());
    Ok(NetworkFiles {
        config: Network { origin, ..given },
        address,
        approval_keys,
        tls_key_pin: key_pin(&der).map_err(|_| invalid())?,
        tls_certificate,
        fingerprint: (fingerprint.as_ref().iter())
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        served,
        relay: None,
    })
}

/// A listener set up: where devices are told to reach it, and the pin of its key.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Configured {
    pub origin: String,
    pub tls_key_pin: String,
}

async fn keep(profile: &str, said: String) -> Hosted<()> {
    let path = Path::new(profile).join("network.json");
    on_disk(move || Ok(write_private(&path, said.as_bytes())?)).await
}

/// Sets the listener up, for the workspace's next start.
pub async fn configure_network(options: &HostOptions, now: i64) -> Hosted<Configured> {
    let given = options.network.clone().ok_or_else(invalid)?;
    let files = network_files(options, given, RelayRead::Check, now).await?;
    let kept = serde_json::to_string(&files.config).map_err(|_| HostError::storage())?;
    keep(&options.profile, kept).await?;
    Ok(Configured {
        origin: files.config.origin,
        tls_key_pin: files.tls_key_pin,
    })
}

/// Turns it off, for the workspace's next start.
pub async fn disable_network(profile: &str) -> Hosted<()> {
    keep(
        profile,
        json!({ "version": 1, "disabled": true }).to_string(),
    )
    .await
}
