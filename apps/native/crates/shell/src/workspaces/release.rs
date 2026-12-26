//! The althar-host release a new workspace or a worker is set up from, as Electron's
//! `apps/desktop/src/main/workspaces/release.ts` finds and checks it: found where the host's own updater finds it (this
//! repository's GitHub releases, tagged `host-v…`), and authenticated before anything of it reaches the server, against a
//! release key the app pins. No field of a manifest is used until its exact bytes check out under a pinned Ed25519 key,
//! for the server's platform, and fresh.
//!
//! Signatures are checked with `ring`'s Ed25519; a key's id is the SHA-256 of its SPKI DER, as in the TS.
//!
//! Not as in the TS: the network is a port, [`Fetch`], which the caller gives (there is no default, as the TS has the
//! global `fetch`); the app can give it `ureq`. Every function here blocks on that port, so it runs on a thread of the
//! caller's own, never the window's. Its cancel is a [`Cancel`] where the TS has an `AbortSignal`. A date is read as an
//! RFC 3339 timestamp, where `Date.parse` is more lenient. A failure of the port, or a listing that isn't JSON, is
//! [`ReleaseProblem::Unreachable`] with its own words; the TS lets the error of `fetch` or `JSON.parse` through as it is.
//! The version comparison of the window's own update check is [`althar_client::elsewhere::model::newer`].

use althar_client::elsewhere::model::newer;
use althar_words::words;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{SHA256, digest};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde_json::{Map, Value};

use super::run::Cancel;
use crate::net;

/// The public halves of the keys host releases are signed with (Ed25519, SPKI PEM). The first is the key host-v0.1.0 was
/// signed with (keyId 22735d0dc71860e22ab718b88997dcb829d6a46dd5d1a7b219b0f36b99464700, the SHA-256 of its DER).
pub const HOST_RELEASE_KEYS: [&str; 1] = ["-----BEGIN PUBLIC KEY-----
MCowBQYDK2VwAyEA4IfWro8ZWZWyiGUIqFKQ425o4UKX6QdGIy30aKM7fKY=
-----END PUBLIC KEY-----
"];

const REPOSITORY: &str = "AltharIDE/althar";
const MAX_MANIFEST_BYTES: usize = 65_536;
const MAX_LISTING_BYTES: usize = 4_194_304;
const MAX_ARCHIVE_BYTES: f64 = 1_073_741_824.0;
const MAX_UNPACKED_BYTES: f64 = 4_294_967_296.0;
/// The DER of an Ed25519 public key, before its 32 bytes.
const ED25519_SPKI: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// A file to take: a release's archive, or a worker's base.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseFile {
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
    pub unpacked_bytes: u64,
}

/// A release, authenticated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostRelease {
    /// The signed envelope, as published: what the server keeps beside the release and checks again.
    pub envelope: Vec<u8>,
    /// The pinned key it checked out under, as PEM.
    pub key: String,
    pub version: String,
    /// The API version it serves, and the fingerprint of how it stores its data.
    pub api_version: i64,
    pub storage: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
    pub unpacked_bytes: u64,
    /// A worker's release without its agents' own programs: its base, which the machine downloads.
    pub base: Option<ReleaseFile>,
}

/// Why no release can be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseProblem {
    NoRelease,
    ReleaseRejected,
    NeedsNewerApp,
    /// The network, or a listing that can't be read, in its own words.
    Unreachable(String),
}

impl ReleaseProblem {
    /// The words the window shows.
    pub fn message(&self) -> String {
        let release = &words().main.app.release;
        match self {
            ReleaseProblem::NoRelease => release.none.to_owned(),
            ReleaseProblem::NeedsNewerApp => release.needs_newer_app.to_owned(),
            ReleaseProblem::ReleaseRejected => release.rejected.to_owned(),
            ReleaseProblem::Unreachable(why) => why.clone(),
        }
    }
}

impl std::fmt::Display for ReleaseProblem {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(&self.message())
    }
}

fn rejected() -> ReleaseProblem {
    ReleaseProblem::ReleaseRejected
}

/// Which product a manifest is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Host,
    Worker,
}

impl Product {
    fn name(self) -> &'static str {
        match self {
            Product::Host => "host",
            Product::Worker => "worker",
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A PEM's DER, where it is one.
fn pem_der(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("-----"))
        .collect();
    base64::engine::general_purpose::STANDARD.decode(body).ok()
}

fn decode(value: Option<&Value>, maximum: usize) -> Result<Vec<u8>, ReleaseProblem> {
    let Some(Value::String(text)) = value else {
        return Err(rejected());
    };
    let bytes = URL_SAFE_NO_PAD.decode(text).map_err(|_| rejected())?;
    if bytes.len() > maximum || URL_SAFE_NO_PAD.encode(&bytes) != *text {
        return Err(rejected());
    }
    Ok(bytes)
}

fn instant(value: Option<&Value>) -> Result<i64, ReleaseProblem> {
    let Some(Value::String(text)) = value else {
        return Err(rejected());
    };
    let at: jiff::Timestamp = text.parse().map_err(|_| rejected())?;
    Ok(at.as_millisecond())
}

/// A whole number from 1 up to `maximum`.
fn natural(value: Option<&Value>, maximum: f64) -> Result<u64, ReleaseProblem> {
    match value.and_then(Value::as_f64) {
        Some(number) if number.fract() == 0.0 && number >= 1.0 && number <= maximum => {
            Ok(number as u64)
        }
        _ => Err(rejected()),
    }
}

fn json(bytes: &[u8]) -> Result<Map<String, Value>, ReleaseProblem> {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err(rejected()),
    }
}

fn is_hex64(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `\d{min,max}` parts joined by dots, three of them.
fn is_version(text: &str, bounded: bool) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_digit())
                && (!bounded || part.len() <= 9)
        })
}

fn https(value: Option<&Value>) -> Result<String, ReleaseProblem> {
    let Some(Value::String(text)) = value else {
        return Err(rejected());
    };
    let at = url::Url::parse(text).map_err(|_| rejected())?;
    if at.scheme() != "https"
        || !at.username().is_empty()
        || at.password().is_some()
        || at.fragment().is_some_and(|fragment| !fragment.is_empty())
    {
        return Err(rejected());
    }
    Ok(at.to_string())
}

/// The release in these bytes, where they authenticate under one of the keys, for this server's architecture, now (in
/// milliseconds since the epoch), and are what's asked for: a workspace's release, or a worker's own (a manifest that
/// says nothing of what it is is a workspace's).
pub fn authenticate_release(
    bytes: &[u8],
    keys: &[String],
    arch: &str,
    now: i64,
    product: Product,
) -> Result<HostRelease, ReleaseProblem> {
    if bytes.len() > MAX_MANIFEST_BYTES || keys.is_empty() {
        return Err(rejected());
    }
    let envelope = json(bytes)?;
    let key_id = match envelope.get("keyId") {
        Some(Value::String(id)) if envelope.get("format").and_then(Value::as_f64) == Some(1.0) => {
            id
        }
        _ => return Err(rejected()),
    };
    let mut found = None;
    for pem in keys {
        let der = pem_der(pem).ok_or_else(rejected)?;
        if hex(digest(&SHA256, &der).as_ref()) == *key_id {
            found = Some((pem, der));
            break;
        }
    }
    let (key, der) = found.ok_or_else(rejected)?;
    let payload = decode(envelope.get("payload"), MAX_MANIFEST_BYTES)?;
    let signature = decode(envelope.get("signature"), 64)?;
    if der.len() != 44 || der[..12] != ED25519_SPKI || signature.len() != 64 {
        return Err(rejected());
    }
    UnparsedPublicKey::new(&ED25519, &der[12..])
        .verify(&payload, &signature)
        .map_err(|_| rejected())?;
    let manifest = json(&payload)?;
    let archive = manifest.get("archive");
    let published = instant(manifest.get("publishedAt"))?;
    let expires = instant(manifest.get("expiresAt"))?;
    let text = |name: &str| manifest.get(name).and_then(Value::as_str);
    let Some(Value::Object(archive)) = archive else {
        return Err(rejected());
    };
    let api_version = manifest
        .get("apiVersion")
        .and_then(Value::as_f64)
        .filter(|number| number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_991.0)
        .ok_or_else(rejected)?;
    let wrong_product = match manifest.get("product") {
        None | Some(Value::Null) => product != Product::Host,
        Some(value) => value.as_str() != Some(product.name()),
    };
    let (Some(version), Some(sha256), Some(address), Some(storage)) = (
        text("version"),
        archive.get("sha256").and_then(Value::as_str),
        archive.get("url").and_then(Value::as_str),
        text("storage"),
    ) else {
        return Err(rejected());
    };
    if manifest.get("format").and_then(Value::as_f64) != Some(1.0)
        || text("platform") != Some("linux")
        || text("arch") != Some(arch)
        || !is_version(version, true)
        || !is_hex64(sha256)
        || !is_hex64(storage)
        || expires <= published
        || published > now + 300_000
        || expires <= now
        || wrong_product
    {
        return Err(rejected());
    }
    let url = https(Some(&Value::String(address.to_owned())))?;
    let base = if product == Product::Worker {
        base_of(manifest.get("base"))?
    } else {
        None
    };
    Ok(HostRelease {
        base,
        envelope: bytes.to_vec(),
        key: key.clone(),
        version: version.to_owned(),
        api_version: api_version as i64,
        storage: storage.to_owned(),
        url,
        sha256: sha256.to_owned(),
        bytes: natural(archive.get("bytes"), MAX_ARCHIVE_BYTES)?,
        unpacked_bytes: natural(manifest.get("unpackedBytes"), MAX_UNPACKED_BYTES)?,
    })
}

/// A worker release's base, without its agents' own programs, where it says one; nothing where it doesn't.
fn base_of(value: Option<&Value>) -> Result<Option<ReleaseFile>, ReleaseProblem> {
    let fields = match value {
        Some(Value::Object(fields)) => fields,
        Some(Value::Array(_)) => return Err(rejected()),
        _ => return Ok(None),
    };
    let sha256 = match fields.get("sha256") {
        Some(Value::String(text)) if is_hex64(text) => text.clone(),
        _ => return Err(rejected()),
    };
    Ok(Some(ReleaseFile {
        url: https(fields.get("url"))?,
        sha256,
        bytes: natural(fields.get("bytes"), MAX_ARCHIVE_BYTES)?,
        unpacked_bytes: natural(fields.get("unpackedBytes"), MAX_UNPACKED_BYTES)?,
    }))
}

/// What the port brings back: the status, and the body, whole.
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

/// The network, given in: GET this address, asking for JSON as `Althar desktop`, stopping when the cancel is called. It
/// blocks, so it is called on the caller's thread. An error is in words.
pub type Fetch<'a> = &'a dyn Fn(&str, &Cancel) -> Result<Response, String>;

/// How long an answer may take where nobody waits on it: whether there is a newer release.
const LOOK: std::time::Duration = std::time::Duration::from_secs(20);

/// How often a request under way looks for being called off.
const HEARS: std::time::Duration = std::time::Duration::from_millis(100);

/// The network as it is, for a [`ReleaseSource`] whose answer nobody waits on: given up after [`LOOK`].
pub fn fetch_soon(url: &str, cancel: &Cancel) -> Result<Response, String> {
    fetched(url, cancel, Some(LOOK))
}

/// The network as it is, for a [`ReleaseSource`]: for as long as it takes, until the person calls it off.
pub fn fetch(url: &str, cancel: &Cancel) -> Result<Response, String> {
    fetched(url, cancel, None)
}

/// The request on a thread of its own, which nothing can stop as it waits: called off, its answer is let go.
fn fetched(
    url: &str,
    cancel: &Cancel,
    within: Option<std::time::Duration>,
) -> Result<Response, String> {
    let (answer, answered) = std::sync::mpsc::channel();
    let asked = url.to_owned();
    std::thread::Builder::new()
        .name("althar-release".into())
        .spawn(move || {
            let _ = answer.send(answer_of(&asked, within));
        })
        .map_err(|error| error.to_string())?;
    loop {
        if let Some(why) = cancel.reason() {
            return Err(why);
        }
        match answered.recv_timeout(HEARS) {
            Ok(answer) => return answer,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
}

///
/// A release of your own may be its manifest whole, as a data address, which Electron's `fetch` reads too.
fn answer_of(url: &str, within: Option<std::time::Duration>) -> Result<Response, String> {
    if let Some(said) = url.strip_prefix("data:application/json;base64,") {
        let body = base64::engine::general_purpose::STANDARD.decode(said);
        return Ok(Response {
            status: 200,
            body: body.map_err(|error| error.to_string())?,
        });
    }
    let answer = net::agent_for(url, within)
        .get(url)
        .header("accept", "application/json")
        .call();
    match answer {
        Ok(mut response) => Ok(Response {
            status: response.status().as_u16(),
            body: (response.body_mut().with_config())
                // One byte past the most any answer may be, so a longer one is refused for its length.
                .limit(MAX_LISTING_BYTES as u64 + 1)
                .read_to_vec()
                .map_err(|error| net::why(&error))?,
        }),
        Err(ureq::Error::StatusCode(status)) => Ok(Response {
            status,
            body: Vec::new(),
        }),
        Err(error) => Err(net::why(&error)),
    }
}

/// Where a release is found.
pub struct ReleaseSource<'a> {
    pub keys: &'a [String],
    /// A manifest's address of its own, for trying a release of your own; else the newest host-v… release on GitHub.
    pub manifest: Option<String>,
    pub fetch: Fetch<'a>,
    /// Milliseconds since the epoch; the clock's where none.
    pub now: Option<i64>,
}

impl ReleaseSource<'_> {
    fn now(&self) -> i64 {
        self.now
            .unwrap_or_else(|| jiff::Timestamp::now().as_millisecond())
    }

    fn read(&self, url: &str, limit: usize, cancel: &Cancel) -> Result<Vec<u8>, ReleaseProblem> {
        let response = (self.fetch)(url, cancel).map_err(ReleaseProblem::Unreachable)?;
        if !(200..300).contains(&response.status) {
            return Err(if response.status == 404 {
                ReleaseProblem::NoRelease
            } else {
                rejected()
            });
        }
        if response.body.len() > limit {
            return Err(rejected());
        }
        Ok(response.body)
    }

    fn listing(&self, cancel: &Cancel) -> Result<Vec<Value>, ReleaseProblem> {
        let url = format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=100");
        let bytes = self.read(&url, MAX_LISTING_BYTES, cancel)?;
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Array(listed)) => Ok(listed),
            Ok(_) => Ok(Vec::new()),
            Err(error) => Err(ReleaseProblem::Unreachable(error.to_string())),
        }
    }
}

/// A published, final release's tag and assets.
fn published(release: &Value) -> Option<(&str, &[Value])> {
    let release = release.as_object()?;
    if release.get("draft") == Some(&Value::Bool(true))
        || release.get("prerelease") == Some(&Value::Bool(true))
    {
        return None;
    }
    let tag = release.get("tag_name")?.as_str()?;
    let assets = release
        .get("assets")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    Some((tag, assets))
}

fn asset<'a>(assets: &'a [Value], name: &str) -> Option<&'a Value> {
    assets
        .iter()
        .find(|one| one.get("name").and_then(Value::as_str) == Some(name))
        .and_then(|one| one.get("browser_download_url"))
}

/// The newest host release for this architecture, authenticated; `NoRelease` where none is published or pinned. Given
/// `api_version`, as setting a workspace up is, the newest that serves that API: a release this app can't speak to is
/// passed over for an older one that it can, and where only newer ones are published, `NeedsNewerApp`. A release of your
/// own (`manifest`) is taken as it is.
pub fn find_release(
    arch: &str,
    source: &ReleaseSource,
    cancel: &Cancel,
    api_version: Option<i64>,
) -> Result<HostRelease, ReleaseProblem> {
    find_product(Product::Host, arch, source, cancel, api_version)
}

/// The newest host release whatever API it serves, for updating a workspace that runs already: one this app can't speak
/// to is said (`update::api_line`), never passed over, since the workspace's own updater would install it.
pub fn find_newest_release(
    arch: &str,
    source: &ReleaseSource,
    cancel: &Cancel,
) -> Result<HostRelease, ReleaseProblem> {
    find_release(arch, source, cancel, None)
}

/// The newest release a worker installs, for this architecture, authenticated: the worker's own, published beside the
/// workspace's; from a release before workers had their own, the workspace's, which carries the worker too.
pub fn find_worker_release(
    arch: &str,
    source: &ReleaseSource,
    cancel: &Cancel,
) -> Result<HostRelease, ReleaseProblem> {
    find_product(Product::Worker, arch, source, cancel, None)
}

fn find_product(
    product: Product,
    arch: &str,
    source: &ReleaseSource,
    cancel: &Cancel,
    api_version: Option<i64>,
) -> Result<HostRelease, ReleaseProblem> {
    if source.keys.is_empty() {
        return Err(ReleaseProblem::NoRelease);
    }
    let now = source.now();
    if let Some(manifest) = &source.manifest {
        let bytes = source.read(manifest, MAX_MANIFEST_BYTES, cancel)?;
        return match authenticate_release(&bytes, source.keys, arch, now, product) {
            Err(error) if product == Product::Worker => {
                let _ = error;
                authenticate_release(&bytes, source.keys, arch, now, Product::Host)
            }
            other => other,
        };
    }
    let mut newer_found = false;
    for release in source.listing(cancel)? {
        let Some((tag, assets)) = published(&release) else {
            continue;
        };
        if !is_host_tag(tag) {
            continue;
        }
        let own = (product == Product::Worker)
            .then(|| asset(assets, &format!("althar-worker-linux-{arch}.json")))
            .flatten()
            .and_then(Value::as_str);
        let at = own.or_else(|| {
            asset(assets, &format!("althar-host-linux-{arch}.json")).and_then(Value::as_str)
        });
        let Some(at) = at else { continue };
        let bytes = source.read(at, MAX_MANIFEST_BYTES, cancel)?;
        let kind = if own.is_some() {
            Product::Worker
        } else {
            Product::Host
        };
        let found = authenticate_release(&bytes, source.keys, arch, now, kind)?;
        match api_version {
            None => return Ok(found),
            Some(wanted) if found.api_version == wanted => return Ok(found),
            Some(wanted) => newer_found |= found.api_version > wanted,
        }
    }
    Err(if newer_found {
        ReleaseProblem::NeedsNewerApp
    } else {
        ReleaseProblem::NoRelease
    })
}

/// `^host-v\d+\.\d+\.\d+$`
fn is_host_tag(tag: &str) -> bool {
    tag.strip_prefix("host-v")
        .is_some_and(|version| is_version(version, false))
}

/// `^host-v(\d{1,9}\.\d{1,9}\.\d{1,9})$`'s version.
fn version_of(tag: &str) -> Option<&str> {
    tag.strip_prefix("host-v")
        .filter(|version| is_version(version, true))
}

/// Whether the newest host release can add a worker, asked before adding one: only a release that publishes the worker's
/// bootstrap (`althar-worker.sh`) and its public key beside its signed manifests carries the worker (host-v0.1.0 came
/// before it), and its manifest must check out under a pinned key. `base`: where that release's files are. A release of
/// your own (`manifest`) is taken as able, unread, its files beside its manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerRelease {
    Ready { version: String, base: String },
    None { newest: Option<String>, why: String },
}

/// Whether the newest host release can add a worker. Only a release that came before workers is `None`; where it can't be
/// found out (the network, a manifest that fails its check), it is an error, and adding goes on.
pub fn worker_release(
    source: &ReleaseSource,
    cancel: &Cancel,
) -> Result<WorkerRelease, ReleaseProblem> {
    let now = source.now();
    if let Some(manifest) = &source.manifest {
        let end = manifest
            .rfind('/')
            .unwrap_or(manifest.len().saturating_sub(1));
        return Ok(WorkerRelease::Ready {
            version: "own".to_owned(),
            base: manifest[..end].to_owned(),
        });
    }
    struct Newest {
        version: String,
        tag: String,
        assets: std::collections::HashMap<String, String>,
    }
    let mut newest: Option<Newest> = None;
    for release in source.listing(cancel)? {
        let Some((tag, assets)) = published(&release) else {
            continue;
        };
        let Some(version) = version_of(tag) else {
            continue;
        };
        if newest
            .as_ref()
            .is_some_and(|best| !newer(version, &best.version))
        {
            continue;
        }
        let named = assets
            .iter()
            .filter_map(|one| {
                Some((
                    one.get("name")?.as_str()?.to_owned(),
                    one.get("browser_download_url")?.as_str()?.to_owned(),
                ))
            })
            .collect();
        newest = Some(Newest {
            version: version.to_owned(),
            tag: tag.to_owned(),
            assets: named,
        });
    }
    let Some(newest) = newest else {
        return Ok(WorkerRelease::None {
            newest: None,
            why: "No host release is published.".to_owned(),
        });
    };
    let missing: Vec<&str> = [
        "althar-worker.sh",
        "althar-host-release.pub",
        "althar-host-linux-x64.json",
    ]
    .into_iter()
    .filter(|name| !newest.assets.contains_key(*name))
    .collect();
    if !missing.is_empty() {
        return Ok(WorkerRelease::None {
            why: format!(
                "{} publishes no {}: it came before workers.",
                newest.tag,
                missing.join(", ")
            ),
            newest: Some(newest.version),
        });
    }
    let bytes = source.read(
        &newest.assets["althar-host-linux-x64.json"],
        MAX_MANIFEST_BYTES,
        cancel,
    )?;
    let signed = authenticate_release(&bytes, source.keys, "x64", now, Product::Host)?;
    if signed.version != newest.version {
        return Err(rejected());
    }
    Ok(WorkerRelease::Ready {
        base: format!(
            "https://github.com/{REPOSITORY}/releases/download/{}",
            newest.tag
        ),
        version: newest.version,
    })
}

/// The newest host release published, by its version (`None` where there's none), for the window to offer an older
/// workspace's update by: whether one would help, before it's run. Nothing of it is trusted beyond that, so it needs no
/// pinned key. Where a release of your own is tried (`manifest`), its version, read from it unchecked.
pub fn newest_host_version(
    source: &ReleaseSource,
    cancel: &Cancel,
) -> Result<Option<String>, ReleaseProblem> {
    if let Some(manifest) = &source.manifest {
        let envelope = json(&source.read(manifest, MAX_MANIFEST_BYTES, cancel)?)?;
        let payload = json(&decode(envelope.get("payload"), MAX_MANIFEST_BYTES)?)?;
        return match payload.get("version") {
            Some(Value::String(version)) if is_version(version, true) => Ok(Some(version.clone())),
            _ => Err(rejected()),
        };
    }
    let mut newest: Option<String> = None;
    for release in source.listing(cancel)? {
        let Some((tag, _)) = published(&release) else {
            continue;
        };
        let Some(version) = version_of(tag) else {
            continue;
        };
        if newest.as_deref().is_none_or(|best| newer(version, best)) {
            newest = Some(version.to_owned());
        }
    }
    Ok(newest)
}

#[cfg(test)]
mod network {
    use super::*;

    #[test]
    fn a_lookup_called_off_ends_at_once_however_long_the_answer_takes() {
        // Takes the connection, and says nothing.
        let quiet = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let at = format!(
            "http://{}/manifest",
            quiet.local_addr().expect("its address")
        );
        let cancel = Cancel::new();
        let calls_off = cancel.clone();
        let caller = std::thread::spawn(move || {
            let _held = quiet.accept();
            calls_off.cancel("Called off.");
            _held
        });
        assert_eq!(fetch(&at, &cancel).err().as_deref(), Some("Called off."));
        drop(caller.join());
    }
}
