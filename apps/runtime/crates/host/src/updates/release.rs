//! A release's signed manifest (apps/host/src/updates/release.ts): authenticated whole, by a key its operator pinned, before
//! any field of it is used.

use althar_kit::js;
use althar_record::json::sha256_hex_of;
use althar_rt_reach::encoded::is_hex;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use super::info::ReleaseInfo;
use crate::config::error::{Code, HostError, Hosted};

pub const MAX_MANIFEST_BYTES: usize = 65_536;
pub const MAX_ARCHIVE_BYTES: u64 = 1_073_741_824;
const MAX_UNPACKED_BYTES: u64 = 4_294_967_296;
const MAX_FILES: u64 = 50_000;
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
const DAY: i64 = 86_400_000;
/// What comes before an Ed25519 public key's 32 bytes in its SPKI form.
const SPKI: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// A processor a release is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Arch {
    X64,
    Arm64,
}

impl Arch {
    pub fn here() -> Self {
        match cfg!(target_arch = "aarch64") {
            true => Self::Arm64,
            false => Self::X64,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::X64 => "x64",
            Self::Arm64 => "arm64",
        }
    }
}

/// Whose release it is: a workspace's, or a worker's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Host,
    Worker,
}

/// What is downloaded, and what it is known by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archive {
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
}

/// What an archive holds, unpacked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holds {
    pub files: u64,
    pub unpacked_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub sequence: u64,
    pub published_at: i64,
    pub expires_at: i64,
    pub arch: Arch,
    pub api_version: u64,
    pub storage: String,
    pub archive: Archive,
    pub holds: Holds,
    /// None in a manifest from before workers had a release of their own, which is a workspace's.
    pub product: Option<Product>,
    /// A worker's release without the agents' own programs, which come on first use: what a worker that knows it downloads.
    pub base: Option<(Archive, Holds)>,
}

impl Manifest {
    pub fn info(&self) -> ReleaseInfo {
        ReleaseInfo {
            version: self.version.clone(),
            updater_protocol: 1,
            api_version: i64::try_from(self.api_version).unwrap_or(i64::MAX),
            storage: self.storage.clone(),
            platform: "linux".to_owned(),
            arch: self.arch,
        }
    }

    /// What is got of it: a worker's release as its base, without the agents' own programs, where it has one; else the whole.
    pub fn first(&self) -> (Archive, Holds) {
        let whole = || (self.archive.clone(), self.holds);
        self.base.clone().unwrap_or_else(whole)
    }

    pub fn product(&self) -> Product {
        self.product.unwrap_or(Product::Host)
    }
}

fn rejected() -> HostError {
    HostError::new(
        Code::ReleaseRejected,
        "The host release failed authentication, compatibility, freshness or rollback protection. Keep the current release and inspect the update source and trusted key.",
    )
}

/// An address a release may come from: HTTPS, with nobody's name or password in it.
pub fn https_url(text: &str) -> Hosted<Url> {
    let url = Url::parse(text).map_err(|_| rejected())?;
    let plain = url.scheme() == "https"
        && url.username().is_empty()
        && url.password().unwrap_or_default().is_empty()
        && url.fragment().unwrap_or_default().is_empty();
    plain.then_some(url).ok_or_else(rejected)
}

/// An Ed25519 public key, by its PEM.
fn public_key(pem: &str) -> Option<[u8; 32]> {
    const BEGIN: &str = "-----BEGIN PUBLIC KEY-----";
    if pem.len() > 4096 {
        return None;
    }
    let begins = js::trim(pem);
    // At the start of a line, as OpenSSL reads one.
    let before = pem.split_once(begins)?.0;
    if !(before.is_empty() || before.ends_with('\n')) {
        return None;
    }
    let (body, _) = begins
        .strip_prefix(BEGIN)?
        .split_once("-----END PUBLIC KEY-----")?;
    let body: String = body.split_ascii_whitespace().collect();
    let der = STANDARD.decode(body).ok()?;
    der.strip_prefix(&SPKI)?.try_into().ok()
}

/// A key's name: the same whatever its PEM's white space and line ends, as it is of the key itself.
pub fn release_identity(pem: &str) -> Hosted<String> {
    let key = public_key(pem).ok_or_else(rejected)?;
    Ok(sha256_hex_of(&[&SPKI[..], &key].concat()))
}

/// Base64url exactly as it is written by whoever has the bytes.
fn decoded(text: &str, most: usize) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(text)
        .ok()
        .filter(|bytes| bytes.len() <= most)
}

/// A time as ISO 8601 writes it in UTC, to the second or the millisecond.
fn date(text: &str) -> Option<i64> {
    match text.strip_suffix('Z') {
        Some(whole) if !text.contains('.') => js::date_parse(&format!("{whole}.000Z")),
        _ => js::date_parse(text),
    }
}

fn is_version(text: &str) -> bool {
    let part = |part: &str| {
        (1..=9).contains(&part.len())
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && (part == "0" || !part.starts_with('0'))
    };
    text.split('.').count() == 3 && text.split('.').all(part)
}

/// A whole number from 1 up to `most`.
fn natural(value: &Value, most: u64) -> Option<u64> {
    let number = value.as_f64()?;
    let whole = number.fract() == 0.0 && number >= 1.0 && number <= most as f64;
    whole.then_some(number as u64)
}

fn hash(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    is_hex(text, 64).then(|| text.to_owned())
}

fn archive(value: &Value) -> Option<Archive> {
    let url = value["url"].as_str()?;
    https_url(url).ok()?;
    Some(Archive {
        url: url.to_owned(),
        sha256: hash(&value["sha256"])?,
        bytes: natural(&value["bytes"], MAX_ARCHIVE_BYTES)?,
    })
}

fn holds(value: &Value) -> Option<Holds> {
    Some(Holds {
        files: natural(&value["files"], MAX_FILES)?,
        unpacked_bytes: natural(&value["unpackedBytes"], MAX_UNPACKED_BYTES)?,
    })
}

fn arch_of(value: &Value) -> Option<Arch> {
    match value.as_str()? {
        "x64" => Some(Arch::X64),
        "arm64" => Some(Arch::Arm64),
        _ => None,
    }
}

fn manifest(value: &Value) -> Option<Manifest> {
    let one = |value: &Value| value.as_f64() == Some(1.0);
    let known = one(&value["format"])
        && one(&value["updaterProtocol"])
        && value["platform"] == "linux"
        && value
            .get("workerProtocol")
            .is_none_or(|protocol| natural(protocol, MAX_SAFE_INTEGER).is_some());
    let version = value["version"].as_str().filter(|text| is_version(text))?;
    let product = match value.get("product") {
        None => None,
        Some(product) => Some(match product.as_str()? {
            "host" => Product::Host,
            "worker" => Product::Worker,
            _ => return None,
        }),
    };
    let base = match value.get("base") {
        None => None,
        Some(base) => Some((archive(base)?, holds(base)?)),
    };
    known.then_some(Manifest {
        version: version.to_owned(),
        sequence: natural(&value["sequence"], MAX_SAFE_INTEGER)?,
        published_at: date(value["publishedAt"].as_str()?)?,
        expires_at: date(value["expiresAt"].as_str()?)?,
        arch: arch_of(&value["arch"])?,
        api_version: natural(&value["apiVersion"], MAX_SAFE_INTEGER)?,
        storage: hash(&value["storage"])?,
        archive: archive(&value["archive"])?,
        holds: holds(value)?,
        product,
        base,
    })
}

/// Which of two versions is the later; one missing its patch has 0.
pub fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let parts = |text: &str| -> [u64; 3] {
        let mut parts = text.split('.').map(|part| part.parse().unwrap_or(0));
        std::array::from_fn(|_| parts.next().unwrap_or(0))
    };
    parts(left).cmp(&parts(right))
}

/// A release whose manifest a pinned key signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Its envelope's digest.
    pub id: String,
    pub manifest: Manifest,
    /// The envelope, as it came.
    pub envelope: Vec<u8>,
}

/// JSON text, which has to be UTF-8; what stands before it as its mark is no part of it.
fn json(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).ok()
}

fn authenticated(bytes: &[u8], keys: &[String], arch: Arch) -> Option<Release> {
    if bytes.len() > MAX_MANIFEST_BYTES || keys.is_empty() || keys.len() > 8 {
        return None;
    }
    let envelope = json(bytes)?;
    if envelope["format"].as_f64() != Some(1.0) {
        return None;
    }
    let signed_by = hash(&envelope["keyId"])?;
    // A pinned key that is none refuses them all, unless one before it signed this.
    let mut signer = None;
    for pem in keys {
        if release_identity(pem).ok()? == signed_by {
            signer = public_key(pem);
            break;
        }
    }
    let payload = decoded(envelope["payload"].as_str()?, MAX_MANIFEST_BYTES)?;
    let signature = decoded(envelope["signature"].as_str()?, 64)?;
    UnparsedPublicKey::new(&ED25519, signer?)
        .verify(&payload, &signature)
        .ok()?;
    let manifest = manifest(&json(&payload)?)?;
    let lasts = manifest.expires_at - manifest.published_at;
    let taken = lasts > 0 && lasts <= 366 * DAY && manifest.arch == arch;
    taken.then(|| Release {
        id: sha256_hex_of(bytes),
        manifest,
        envelope: bytes.to_vec(),
    })
}

/// A release's envelope, authenticated: no field, address or code of it is used until its exact bytes are.
pub fn authenticate_release(bytes: &[u8], keys: &[String], arch: Arch) -> Hosted<Release> {
    authenticated(bytes, keys, arch).ok_or_else(rejected)
}

/// What a release has to be to come after the one installed.
pub struct ReleasePolicy<'a> {
    pub keys: &'a [String],
    pub now: i64,
    pub arch: Arch,
    pub minimum_sequence: u64,
    pub installed_version: &'a str,
}

/// A workspace's release, authenticated, in its time, and later than the one installed.
pub fn verify_release(bytes: &[u8], policy: &ReleasePolicy<'_>) -> Hosted<Release> {
    let release = authenticate_release(bytes, policy.keys, policy.arch)?;
    let is = &release.manifest;
    let taken = is.published_at <= policy.now + 300_000
        && is.expires_at > policy.now
        && is.product() == Product::Host
        && is.sequence > policy.minimum_sequence
        && compare_versions(&is.version, policy.installed_version).is_gt();
    taken.then_some(release).ok_or_else(rejected)
}
