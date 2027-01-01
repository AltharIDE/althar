//! A workspace whose workers its operator enrolls: the certificates and the relay their own authority made, named in the
//! profile's `workers.json` (`tlsFiles` and `relayFiles`, packages/runtime/src/api/workerWorkspace/network.ts). Each file is read
//! only where it is this person's alone, by that one name, and no secret from where a task's agent could have written it.

use std::io::{Error, ErrorKind};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_kit::files::{PrivateFileError, read_alone, write_private};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::sign::CertifiedKey;
use rustls::{InconsistentKeys, RootCertStore};
use serde::{Deserialize, Serialize};
use x509_parser::prelude::{FromDer, X509Certificate};

use crate::peer::Peer;
use crate::relay::HomeRelay;
use crate::{WorkersError, WorkersErrorCode};

/// What says in a profile whether its workspace takes workers.
pub(crate) const CONFIGURATION: &str = "workers.json";
/// The longest a certificate or a key's file is.
const MOST_PEM: usize = 65_536;
const MOST_LINK: usize = 4096;
const MOST_TOKEN: usize = 128;

/// What `workers.json` names.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Named {
    pub address: String,
    pub port: u16,
    pub ca: PathBuf,
    pub certificate: PathBuf,
    pub key: PathBuf,
    #[serde(default)]
    pub relay: Option<PathBuf>,
}

/// The files, each PEM.
pub(crate) struct Files {
    pub address: IpAddr,
    pub ca: Vec<u8>,
    pub certificate: Vec<u8>,
    pub key: Vec<u8>,
}

pub(crate) fn invalid() -> WorkersError {
    WorkersError::invalid(
        "Workers need an IP listen address, a certificate authority, and a matching private TLS certificate and key outside project folders",
    )
}

/// Why a file isn't read: one that isn't this person's alone is said so.
pub(crate) fn private(error: PrivateFileError) -> WorkersError {
    match error {
        PrivateFileError::System(_) => invalid(),
        error => WorkersError::new(WorkersErrorCode::UnsafePermissions, error.to_string()),
    }
}

/// The folders a task's agent may write, or the workspace keeps itself: no operator's secret is taken from there.
pub(crate) struct Kept<'a> {
    pub profile: &'a Path,
    pub worktrees: &'a Path,
}

/// Where a folder really is, or would be.
fn canonical(folder: &Path) -> Result<PathBuf, Error> {
    match std::fs::canonicalize(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(folder.to_owned()),
        found => found,
    }
}

fn pem(path: &Path, most: usize) -> Result<Vec<u8>, WorkersError> {
    let read = read_alone(path, most).map_err(private)?;
    read.filter(|read| !read.is_empty()).ok_or_else(invalid)
}

impl Named {
    /// Its certificates and key, read and matching.
    pub(crate) fn files(&self, kept: &Kept<'_>) -> Result<Files, WorkersError> {
        let address = self.address.parse().map_err(|_| invalid())?;
        let named = [&self.ca, &self.certificate, &self.key];
        if !named.iter().all(|path| path.is_absolute()) {
            return Err(invalid());
        }
        let key = std::fs::canonicalize(&self.key).map_err(|_| invalid())?;
        for folder in [kept.profile, kept.worktrees] {
            if key.starts_with(canonical(folder).map_err(|_| invalid())?) {
                return Err(invalid());
            }
        }
        let files = Files {
            address,
            ca: pem(&self.ca, MOST_PEM)?,
            certificate: pem(&self.certificate, MOST_PEM)?,
            key: pem(&self.key, MOST_PEM)?,
        };
        match files.is_whole() {
            true => Ok(files),
            false => Err(invalid()),
        }
    }

    /// Its relay's link, where it names one.
    pub(crate) fn relay(&self, kept: &Kept<'_>) -> Result<Option<HomeRelay>, WorkersError> {
        let Some(path) = &self.relay else {
            return Ok(None);
        };
        // Which of them is wrong is never said, nor anything they hold.
        linked(path, kept).map(Some).ok_or_else(|| {
            let why = "Choose a private worker relay link and credentials outside project folders.";
            WorkersError::invalid(why)
        })
    }
}

/// `workers.json` as it is written.
#[derive(Serialize)]
struct Written<'a> {
    version: u8,
    address: &'a str,
    port: u16,
    ca: &'a Path,
    certificate: &'a Path,
    key: &'a Path,
    #[serde(skip_serializing_if = "Option::is_none")]
    relay: Option<&'a Path>,
}

/// Has a profile's workspace take workers as its operator says, from its next start, or none (`configureWorkers`): what is named
/// is read first, and where any of it can't be used, nothing changes. It blocks on the disk.
pub fn configure(
    profile: &Path,
    worktrees: &Path,
    named: Option<&Named>,
) -> Result<(), WorkersError> {
    let kept = Kept { profile, worktrees };
    if let Some(named) = named {
        named.files(&kept)?;
        named.relay(&kept)?;
    }
    let written = named.map(|named| Written {
        version: 1,
        address: &named.address,
        port: named.port,
        ca: &named.ca,
        certificate: &named.certificate,
        key: &named.key,
        relay: named.relay.as_deref(),
    });
    let written = serde_json::to_vec(&written).map_err(|_| invalid())?;
    write_private(&profile.join(CONFIGURATION), &written).map_err(|_| invalid())
}

/// The fingerprint a worker's certificate is enrolled by (`workerCertificate`). It blocks on the disk.
pub fn certificate(path: &Path) -> Result<String, WorkersError> {
    let read = read_alone(path, MOST_PEM).map_err(private)?;
    let fingerprint = || {
        let read = read?;
        let der = CertificateDer::from_pem_slice(&read);
        let der = der.unwrap_or_else(|_| CertificateDer::from(read));
        let (rest, certificate) = X509Certificate::from_der(&der).ok()?;
        let is_worker = rest.is_empty() && !certificate.is_ca();
        is_worker.then(|| Peer::of(&der).fingerprint())
    };
    let why = "Choose the worker client certificate in PEM format";
    fingerprint().ok_or_else(|| WorkersError::invalid(why))
}

impl Files {
    /// Whether the authority is one, and the key is the certificate's.
    fn is_whole(&self) -> bool {
        let is_authority = CertificateDer::from_pem_slice(&self.ca)
            .is_ok_and(|der| X509Certificate::from_der(&der).is_ok_and(|(_, read)| read.is_ca()));
        let certificates: Result<Vec<_>, _> =
            CertificateDer::pem_slice_iter(&self.certificate).collect();
        let (Ok(certificates), Ok(key)) = (certificates, PrivateKeyDer::from_pem_slice(&self.key))
        else {
            return false;
        };
        let signs = rustls::crypto::ring::sign::any_supported_type(&key);
        let matches = signs.is_ok_and(|signs| {
            matches!(
                CertifiedKey::new(certificates, signs).keys_match(),
                Ok(()) | Err(rustls::Error::InconsistentKeys(InconsistentKeys::Unknown))
            )
        });
        is_authority && matches
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Link {
    url: String,
    token_file: PathBuf,
    ca_file: PathBuf,
}

fn linked(path: &Path, kept: &Kept<'_>) -> Option<HomeRelay> {
    let worktrees = canonical(kept.worktrees).ok()?;
    let is_outside = |path: &Path| {
        path.is_absolute()
            && std::fs::canonicalize(path).is_ok_and(|path| !path.starts_with(&worktrees))
    };
    if !is_outside(path) {
        return None;
    }
    let link: Link = serde_json::from_slice(&read_alone(path, MOST_LINK).ok()??).ok()?;
    if !is_outside(&link.ca_file) || !is_outside(&link.token_file) {
        return None;
    }
    let authority = read_alone(&link.ca_file, MOST_PEM).ok()??;
    let token = String::from_utf8(read_alone(&link.token_file, MOST_TOKEN).ok()??).ok()?;
    let mut trusted = RootCertStore::empty();
    for certificate in CertificateDer::pem_slice_iter(&authority) {
        trusted.add(certificate.ok()?).ok()?;
    }
    HomeRelay::of(&link.url, althar_kit::js::trim(&token), Arc::new(trusted))
}
