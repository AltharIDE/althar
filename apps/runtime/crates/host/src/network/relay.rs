//! Phones in through Althar's relay (apps/host/src/network/relay.ts; apps/relay/PROTOCOL.md): the private file
//! `configure-network --relay` names, which says where the workspace's relay pass and relay key are kept, the relay's domain,
//! and, for a self-hosted or test relay, the certificate authority its nodes' certificates come from. Every file is the host
//! user's own, private and outside project storage; the key is outside the profile too. None of what they hold is ever said.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_kit::files::read_alone;
use althar_relay::names::Names;
use althar_rt_reach::certificates::{der_of, is_authority};
use althar_rt_reach::relay::pass::{RelayKey, read_any};
use serde::Deserialize;
use serde_json::Value;

use crate::config::error::{HostError, Hosted};
use crate::config::options::is_plain;
use crate::config::private::{is_inside, on_disk};

/// Althar's own relay.
const DOMAIN: &str = "althar-relay.net";
const MOST_PASS: usize = 16 * 1024;

fn invalid(words: &'static str) -> HostError {
    HostError::invalid(words)
}

fn refused() -> HostError {
    invalid(
        "Choose a private relay file, pass, key and authority, outside project folders, as the host README shows.",
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    version: u8,
    /// The signed pass, as Althar Cloud gave it; renewals are written over it.
    pass: String,
    /// The relay key: the 32 raw bytes of an Ed25519 private key.
    key: String,
    #[serde(default)]
    domain: Option<String>,
    #[serde(default)]
    ca: Option<String>,
}

/// What the relay's file names, read and checked.
pub struct RelayFiles {
    pub domain: String,
    pub pass_path: PathBuf,
    /// The pass as read, sent on to the relay exactly so.
    pub pass: Value,
    pub key: Arc<RelayKey>,
    /// An authority's certificate, PEM.
    pub ca: Option<Vec<u8>>,
}

fn pass_at(path: &Path) -> Hosted<Value> {
    let kept = read_alone(path, MOST_PASS)?;
    let kept = kept.ok_or_else(|| invalid("The relay pass file is missing."))?;
    serde_json::from_slice(&kept).map_err(|_| {
        invalid("The relay pass file isn’t JSON. Write the pass Althar Cloud gave, as it gave it.")
    })
}

/// The pass where it is kept: read again for each renewal.
pub async fn read_pass_file(path: PathBuf) -> Hosted<Value> {
    on_disk(move || pass_at(&path)).await
}

/// A file's own bytes, each gone from memory with them.
struct Seed(Vec<u8>);

impl Drop for Seed {
    fn drop(&mut self) {
        self.0.fill(0);
        // The compiler would leave out a write nothing reads.
        std::hint::black_box(&self.0);
    }
}

/// Reads and checks everything the relay file names: that the pass is a pass, for this relay key, and, given `now`, hasn't ended
/// (whose workspace it is, the running workspace checks). Nothing is kept from a file that fails.
pub(crate) fn relay_files(
    profile: &Path,
    worktrees: &Path,
    path: &str,
    now: Option<i64>,
) -> Hosted<RelayFiles> {
    let is_clean = |path: &str| Path::new(path).is_absolute() && is_plain(path);
    let real = |path: &Path| std::fs::canonicalize(path).map_err(|_| refused());
    if !is_clean(path) {
        return Err(refused());
    }
    let (worktrees, profile) = (real(worktrees)?, real(profile)?);
    let path = Path::new(path);
    if is_inside(&worktrees, &real(path)?) {
        return Err(refused());
    }
    let kept = read_alone(path, 4096)?.ok_or_else(|| invalid("The relay file is missing."))?;
    let is_domain = |domain: &String| Names::new(domain).is_some();
    let named: Option<Named> = serde_json::from_slice(&kept).ok();
    let named = named.filter(|named| named.version == 1 && named.domain.iter().all(is_domain));
    let named = named.ok_or_else(|| {
        invalid(
            "The relay file isn’t one this host reads: version 1, pass, key, and optionally domain and ca.",
        )
    })?;
    for file in [&named.pass, &named.key].into_iter().chain(&named.ca) {
        if !is_clean(file) || is_inside(&worktrees, &real(Path::new(file))?) {
            return Err(refused());
        }
    }
    if is_inside(&profile, &real(Path::new(&named.key))?) {
        return Err(invalid("Keep the relay key outside the host profile."));
    }
    let seed = read_alone(Path::new(&named.key), 64)?.map(Seed);
    let seed = seed.ok_or_else(|| invalid("The relay key file is missing."))?;
    if seed.0.len() != 32 {
        return Err(invalid(
            "The relay key file holds the 32 raw bytes of an Ed25519 private key.",
        ));
    }
    let key = RelayKey::of(&seed.0).ok_or_else(|| {
        invalid("This relay key is one no signature can be trusted under. Make a new one.")
    })?;
    let ca = named.ca.as_deref().map(|ca| {
        let ca = read_alone(Path::new(ca), 64 * 1024)?;
        let ca = ca.ok_or_else(|| invalid("The relay authority file is missing."))?;
        let is_one = der_of(&ca).and_then(|der| is_authority(&der));
        is_one.unwrap_or(false).then_some(ca).ok_or_else(|| {
            invalid("The relay authority file isn’t a certificate authority’s certificate.")
        })
    });
    let ca = ca.transpose()?;
    let pass_path = PathBuf::from(&named.pass);
    let pass = pass_at(&pass_path)?;
    let (read, its_key) = read_any(&pass).ok_or_else(|| {
        invalid("The relay pass file isn’t a relay pass. Write the pass Althar Cloud gave, as it gave it.")
    })?;
    if its_key != key.public_key() {
        return Err(invalid("This relay pass is for another relay key."));
    }
    if now.is_some_and(|now| read.not_after <= now) {
        return Err(invalid(
            "This relay pass has ended. Get a new one from Althar Cloud.",
        ));
    }
    Ok(RelayFiles {
        domain: named.domain.unwrap_or_else(|| DOMAIN.to_owned()),
        pass_path,
        pass,
        key: Arc::new(key),
        ca,
    })
}
