//! The workspace is its own certificate authority for its workers (packages/runtime/src/api/workerWorkspace/authority.ts;
//! ADR-103). Made the first time the workspace is asked to take a worker, and kept in the profile's private `workers` folder: the
//! authority's key and certificate, and the certificate its worker port serves, signed by it. Nobody makes or copies one. A
//! worker makes its own key, and the workspace signs it once the person adds it, as a client's certificate naming its worker ID.
//! The authority only gets a worker through the TLS handshake: the workspace still takes only a key its ledger enrolled. A worker
//! trusts this authority alone, and checks that the workspace's certificate carries [`SERVER_NAME`], whatever address it reached
//! it at, so the workspace can move between addresses without new certificates.

use std::path::Path;

use althar_kit::files::{create_private, private_directory, read_private};
use althar_rt_reach::certificates::{
    Certified, Lasting, TheirKey, authority_signed, client_signed, new_authority,
};
use serde::{Deserialize, Serialize};

use crate::{WorkersError, WorkersErrorCode};

/// The name the workspace's worker certificate carries, and a worker checks with the workspace's own authority.
pub const SERVER_NAME: &str = "home.althar.invalid";
/// The longest `authority.json` is.
const MOST: usize = 16_384;

#[derive(Deserialize, Serialize)]
struct Pair {
    certificate: String,
    key: String,
}

/// `authority.json` as every release keeps it: the certificate of the workspace's port under the key it had first, `home`.
#[derive(Deserialize, Serialize)]
struct Stored {
    version: u8,
    authority: Pair,
    home: Pair,
}

impl From<Pair> for Certified {
    fn from(Pair { certificate, key }: Pair) -> Self {
        Self { certificate, key }
    }
}

impl From<&Certified> for Pair {
    fn from(certified: &Certified) -> Self {
        Self {
            certificate: certified.certificate.clone(),
            key: certified.key.clone(),
        }
    }
}

/// The workspace's authority for its workers.
#[derive(Clone, Debug)]
pub struct Authority {
    authority: Certified,
    /// What its worker port serves.
    pub serves: Certified,
}

impl Authority {
    /// The authority's certificate, PEM: what a worker trusts.
    pub fn certificate(&self) -> &str {
        &self.authority.certificate
    }

    /// The workspace's authority: the one it keeps, or a new one, made and kept now. It blocks on the disk.
    pub fn of(profile: &Path, now: i64) -> Result<Self, WorkersError> {
        let folder = private_directory(&profile.join("workers")).map_err(unkept)?;
        let path = folder.join("authority.json");
        if let Some(kept) = read_private(&path, MOST).map_err(unkept)? {
            return Self::read(&kept);
        }
        let made = Self::made(now).map_err(unkept)?;
        let stored = Stored {
            version: 1,
            authority: (&made.authority).into(),
            home: (&made.serves).into(),
        };
        let stored = serde_json::to_vec(&stored).map_err(unkept)?;
        // Two first asks at once keep whichever was written first.
        if create_private(&path, &stored).map_err(unkept)? {
            return Ok(made);
        }
        let kept = read_private(&path, MOST).map_err(unkept)?;
        Self::read(&kept.unwrap_or_default())
    }

    fn read(kept: &[u8]) -> Result<Self, WorkersError> {
        let stored: Option<Stored> = serde_json::from_slice(kept).ok();
        let stored = stored.filter(|stored| stored.version == 1).ok_or_else(|| {
            let why = "The workspace’s worker certificates can’t be read. Move workers/authority.json aside to make new ones.";
            WorkersError::invalid(why)
        })?;
        Ok(Self {
            authority: stored.authority.into(),
            serves: stored.home.into(),
        })
    }

    fn made(now: i64) -> Result<Self, althar_rt_reach::certificates::CertificateError> {
        let authority = new_authority("Althar workspace workers", now)?;
        let hosts = [SERVER_NAME.to_owned()];
        let name = "Althar workspace";
        let serves = authority_signed(name, &hosts, now, &authority, None, Lasting::Long)?;
        Ok(Self { authority, serves })
    }

    /// Signs a worker's key as its client's certificate, PEM.
    pub fn issue(&self, key: &TheirKey, worker_id: &str, now: i64) -> Result<String, WorkersError> {
        client_signed(worker_id, key, now, &self.authority).map_err(|_| unsignable())
    }
}

/// A worker's key, as it sends it: only a P-256 key, as a worker makes it. The workspace signs nothing else.
pub fn worker_key(spki: &[u8]) -> Result<TheirKey, WorkersError> {
    TheirKey::read(spki).ok_or_else(unsignable)
}

/// How the ledger knows a worker by its own key: the same worker through a certificate signed again.
pub fn key_fingerprint(key: &TheirKey) -> String {
    format!("key:{}", key.fingerprint())
}

fn unsignable() -> WorkersError {
    WorkersError::invalid(
        "The worker’s key isn’t one the workspace can sign: it needs a P-256 public key.",
    )
}

fn unkept(error: impl std::fmt::Display) -> WorkersError {
    WorkersError::new(WorkersErrorCode::UnsafePermissions, error.to_string())
}
