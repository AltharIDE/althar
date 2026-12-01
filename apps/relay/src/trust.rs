//! Trust (PROTOCOL.md §6): the one root key a node is configured with, the bundles it signs, and the node's copy of
//! the newest one.
//!
//! A bundle is accepted only with the root's signature and a higher `seq` than the one held, and is written to disk
//! (to a file beside the old one, flushed, then renamed over it) before it is used, so a restart starts from the
//! newest bundle and never forgets a revocation. A bundle lasts until its `expiresAt`, and never more than 7 days
//! from its `issuedAt`; a node holding none that is still current refuses new links and keeps the ones it has.
//!
//! Fields a bundle carries that this relay doesn't know are ignored, so Althar Cloud can add one (`revoked.keys`
//! is coming) without taking every relay down. The signature is checked over the bundle exactly as received,
//! unknown fields included; fields the relay reads must appear once.

use std::{
    collections::HashSet,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::Arc,
};

use serde::Deserialize;
use thiserror::Error;
use tokio::sync::{Mutex, watch};

use crate::{
    canonical::canonical,
    keys::{self, PublicKey},
    names::HomeId,
    pass::MAX_KID,
    time::Timestamp,
};

/// What a bundle's signature is over, before its canonical JSON.
pub const DOMAIN: &str = "althar.relay-trust.v1\n";
/// The longest a bundle lasts, whatever its `expiresAt` says.
pub const LIFETIME_MS: i64 = 7 * 24 * 3_600_000;
/// The largest bundle read, from the network or from disk.
pub const MAX_BYTES: usize = 4 << 20;
/// The most signing keys a bundle may list; a rotation lists two.
const MAX_KEYS: usize = 64;
/// The largest `seq`: past it, JavaScript can't tell two apart.
const MAX_SEQ: u64 = (1 << 53) - 1;

/// A pass-signing key, and the window of issue times it signs for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SigningKey {
    /// The id a pass's `kid` names.
    pub kid: String,
    /// The Ed25519 public key.
    pub key: PublicKey,
    /// Passes issued from this instant…
    pub from: Timestamp,
    /// …until just before this one are this key's.
    pub until: Timestamp,
}

/// A trust bundle whose root signature has been checked.
#[derive(Clone, Debug)]
pub struct Bundle {
    /// Its sequence number: only a higher one replaces it.
    pub seq: u64,
    /// When the root signed it.
    pub issued_at: Timestamp,
    /// When it says it ends.
    pub expires_at: Timestamp,
    keys: Vec<SigningKey>,
    revoked_homes: HashSet<HomeId>,
    revoked_serials: HashSet<String>,
    raw: Vec<u8>,
}

/// Why a bundle isn't accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum BundleProblem {
    /// Larger than [`MAX_BYTES`].
    #[error("the bundle is larger than {MAX_BYTES} bytes")]
    TooLarge,
    /// Not a bundle of the protocol's shape.
    #[error("malformed bundle: {0}")]
    Malformed(&'static str),
    /// Not signed by this node's root.
    #[error("the bundle isn't signed by this node's trust root")]
    Signature,
}

// Unknown fields are ignored (see the module's notes); a known field that appears twice is refused by serde.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BundleWire {
    v: u64,
    seq: u64,
    issued_at: String,
    expires_at: String,
    keys: Vec<KeyWire>,
    revoked: RevokedWire,
}

#[derive(Deserialize)]
struct KeyWire {
    kid: String,
    key: String,
    from: String,
    until: String,
}

#[derive(Deserialize)]
struct RevokedWire {
    homes: Vec<String>,
    serials: Vec<String>,
}

#[derive(Deserialize)]
struct SignedBundleWire {
    bundle: BundleWire,
    sig: String,
}

impl Bundle {
    /// Reads a signed bundle and checks the root's signature over it.
    pub fn from_json(raw: &[u8], root: &PublicKey) -> Result<Self, BundleProblem> {
        let malformed = BundleProblem::Malformed;
        if raw.len() > MAX_BYTES {
            return Err(BundleProblem::TooLarge);
        }
        // Read twice: as the fields the relay uses (which refuses a repeated one), and as the JSON it is, whose
        // canonical form, unknown fields and all, is what the root signed.
        let wire: SignedBundleWire =
            serde_json::from_slice(raw).map_err(|_| malformed("not a signed bundle"))?;
        let whole: serde_json::Value =
            serde_json::from_slice(raw).map_err(|_| malformed("not a signed bundle"))?;
        let signature = keys::signature(&wire.sig).ok_or(malformed("sig"))?;
        let message = format!("{DOMAIN}{}", canonical(&whole["bundle"]));
        if !keys::verify(root, message.as_bytes(), &signature) {
            return Err(BundleProblem::Signature);
        }
        let body = wire.bundle;
        if body.v != 1 {
            return Err(malformed("v"));
        }
        if body.seq > MAX_SEQ {
            return Err(malformed("seq"));
        }
        let time = |text: &str, field| Timestamp::parse(text).ok_or(malformed(field));
        let issued_at = time(&body.issued_at, "issuedAt")?;
        let expires_at = time(&body.expires_at, "expiresAt")?;
        if expires_at <= issued_at {
            return Err(malformed("expiresAt"));
        }
        if body.keys.len() > MAX_KEYS {
            return Err(malformed("keys"));
        }
        let mut signing = Vec::with_capacity(body.keys.len());
        for key in body.keys {
            let entry = SigningKey {
                key: keys::public_key(&key.key).ok_or(malformed("keys.key"))?,
                from: time(&key.from, "keys.from")?,
                until: time(&key.until, "keys.until")?,
                kid: key.kid,
            };
            if entry.kid.len() > MAX_KID
                || entry.from >= entry.until
                || signing
                    .iter()
                    .any(|held: &SigningKey| held.kid == entry.kid)
            {
                return Err(malformed("keys"));
            }
            signing.push(entry);
        }
        let revoked_homes = body
            .revoked
            .homes
            .iter()
            .map(|home| HomeId::from_id(home))
            .collect::<Option<HashSet<_>>>()
            .ok_or(malformed("revoked.homes"))?;
        if !body.revoked.serials.iter().all(|serial| {
            !serial.is_empty() && serial.len() <= 32 && serial.bytes().all(|b| b.is_ascii_digit())
        }) {
            return Err(malformed("revoked.serials"));
        }
        Ok(Self {
            seq: body.seq,
            issued_at,
            expires_at,
            keys: signing,
            revoked_homes,
            revoked_serials: body.revoked.serials.into_iter().collect(),
            raw: raw.to_vec(),
        })
    }

    /// When the bundle stops authorizing new links: its `expiresAt`, or 7 days after its issue if that's sooner.
    pub fn lapses_at(&self) -> Timestamp {
        self.expires_at.min(self.issued_at.add_millis(LIFETIME_MS))
    }

    /// Whether the bundle is in force at `now` (§6): from its `issuedAt`, until it lapses.
    pub fn current_at(&self, now: Timestamp) -> bool {
        self.issued_at <= now && now < self.lapses_at()
    }

    /// The signing key `kid` names.
    pub fn key(&self, kid: &str) -> Option<&SigningKey> {
        self.keys.iter().find(|key| key.kid == kid)
    }

    /// Whether every pass for `home` is revoked.
    pub fn revokes_home(&self, home: &HomeId) -> bool {
        self.revoked_homes.contains(home)
    }

    /// Whether the pass with this serial is revoked.
    pub fn revokes_serial(&self, serial: &str) -> bool {
        self.revoked_serials.contains(serial)
    }

    /// The bytes it was read from, signature and all, as they are kept on disk.
    pub fn raw(&self) -> &[u8] {
        &self.raw
    }
}

/// What came of offering a bundle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// It was newer: it is on disk and in use.
    Accepted {
        /// The seq now held.
        seq: u64,
    },
    /// The node already holds this seq or a higher one.
    Stale {
        /// The seq held.
        held: u64,
        /// The seq offered.
        offered: u64,
    },
}

/// Why an offered bundle wasn't taken.
#[derive(Debug, Error)]
pub enum TrustError {
    /// It isn't a valid bundle from this node's root.
    #[error(transparent)]
    Bundle(#[from] BundleProblem),
    /// It has already lapsed, so it could never be used.
    #[error("the bundle lapsed at {0}")]
    Lapsed(Timestamp),
    /// It isn't in force until this instant, ahead of this node's clock.
    #[error("the bundle isn't in force until {0}")]
    NotYet(Timestamp),
    /// It couldn't be written to disk, so it isn't used either.
    #[error("couldn't store the trust bundle: {0}")]
    Store(#[source] io::Error),
}

/// Why the stored bundle wasn't loaded at start.
#[derive(Debug, Error)]
pub enum LoadError {
    /// The file couldn't be read.
    #[error("couldn't read the stored trust bundle {path}: {source}")]
    Read {
        /// The state file.
        path: PathBuf,
        /// What reading it said.
        source: io::Error,
    },
    /// The file isn't a bundle signed by the configured root.
    #[error("the stored trust bundle {path} isn't usable: {problem}")]
    Invalid {
        /// The state file.
        path: PathBuf,
        /// What's wrong with it.
        problem: BundleProblem,
    },
}

/// The node's trust: its root, where its bundle is kept, and the bundle it holds.
pub struct Trust {
    root: PublicKey,
    path: PathBuf,
    held: watch::Sender<Option<Arc<Bundle>>>,
    offering: Mutex<()>,
}

impl Trust {
    /// Trust in `root`, starting from the bundle stored at `path` if there is one. A missing file starts with no
    /// bundle; an unreadable or invalid one does too, and says why, so the operator hears of it.
    pub fn open(root: PublicKey, path: PathBuf) -> (Self, Option<LoadError>) {
        let (held, problem) = match read_stored(&path) {
            Ok(None) => (None, None),
            Ok(Some(raw)) => match Bundle::from_json(&raw, &root) {
                Ok(bundle) => (Some(Arc::new(bundle)), None),
                Err(problem) => (
                    None,
                    Some(LoadError::Invalid {
                        path: path.clone(),
                        problem,
                    }),
                ),
            },
            Err(source) => (
                None,
                Some(LoadError::Read {
                    path: path.clone(),
                    source,
                }),
            ),
        };
        let trust = Self {
            root,
            path,
            held: watch::Sender::new(held),
            offering: Mutex::new(()),
        };
        (trust, problem)
    }

    /// The newest bundle held, lapsed or not: a lapsed one still says which seq a new one must beat.
    pub fn held(&self) -> Option<Arc<Bundle>> {
        self.held.borrow().clone()
    }

    /// The bundle held, if it can still authorize a new link at `now`.
    pub fn current(&self, now: Timestamp) -> Option<Arc<Bundle>> {
        self.held().filter(|bundle| bundle.current_at(now))
    }

    /// Hears of every newly accepted bundle, so live links can be checked against its revocations.
    pub fn subscribe(&self) -> watch::Receiver<Option<Arc<Bundle>>> {
        self.held.subscribe()
    }

    /// Offers a bundle fetched at `now`: kept only if it is signed by the root, newer than the one held and
    /// current, and only once it is safely on disk.
    pub async fn offer(&self, raw: Vec<u8>, now: Timestamp) -> Result<Offer, TrustError> {
        let bundle = Bundle::from_json(&raw, &self.root)?;
        // One offer at a time, so two can't both pass the seq check and race to disk.
        let _offering = self.offering.lock().await;
        if let Some(held) = self.held()
            && bundle.seq <= held.seq
        {
            return Ok(Offer::Stale {
                held: held.seq,
                offered: bundle.seq,
            });
        }
        // A bundle issued ahead of this node's clock isn't stored for later: holding it would put the one in force
        // out of use until then, refusing every new link. It is fetched again in 30 seconds, and taken once it's
        // in force.
        if now < bundle.issued_at {
            return Err(TrustError::NotYet(bundle.issued_at));
        }
        if !bundle.current_at(now) {
            return Err(TrustError::Lapsed(bundle.lapses_at()));
        }
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || store(&path, &raw))
            .await
            .map_err(|join| TrustError::Store(io::Error::other(join)))?
            .map_err(TrustError::Store)?;
        let seq = bundle.seq;
        self.held.send_replace(Some(Arc::new(bundle)));
        Ok(Offer::Accepted { seq })
    }
}

fn read_stored(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
        Ok(meta) if meta.len() > MAX_BYTES as u64 => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "larger than any trust bundle",
            ));
        }
        Ok(_) => {}
    }
    std::fs::read(path).map(Some)
}

/// Writes `raw` to `path` so that a crash leaves either the old file or the new one, whole: a new file beside it,
/// flushed to disk, renamed over it, then the folder flushed so the rename lasts.
fn store(path: &Path, raw: &[u8]) -> io::Result<()> {
    let folder = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("trust");
    let suffix = keys::random_id("").unwrap_or_else(|| std::process::id().to_string());
    let temporary = folder.join(format!(".{name}.{suffix}.tmp"));
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(raw)?;
        file.sync_all()?;
        std::fs::rename(&temporary, path)
    })();
    if written.is_err() {
        // Best effort: the error being returned is what matters.
        let _ = std::fs::remove_file(&temporary);
        return written;
    }
    #[cfg(unix)]
    std::fs::File::open(folder)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// A change to a JSON object, for tables of malformed cases.
    pub(crate) type Edit = Box<dyn Fn(&mut Value)>;

    pub(crate) fn vectors() -> Value {
        serde_json::from_str(include_str!("../testdata/vectors.json")).unwrap_or(Value::Null)
    }

    /// The vectors' key called `name`.
    pub(crate) fn key(name: &str) -> PublicKey {
        match keys::public_key(
            vectors()["keys"][name]["publicKey"]
                .as_str()
                .unwrap_or_default(),
        ) {
            Some(key) => key,
            None => panic!("the vectors' {name} key"),
        }
    }

    pub(crate) fn root() -> PublicKey {
        key("root")
    }

    /// The vectors' bundle, changed by `edit` and signed again with the vectors' root.
    pub(crate) fn signed_bundle(edit: impl FnOnce(&mut Value)) -> Vec<u8> {
        let vectors = vectors();
        let mut body = vectors["bundle"]["signed"]["bundle"].clone();
        edit(&mut body);
        let message = format!("{DOMAIN}{}", canonical(&body));
        let seed = vectors["keys"]["root"]["seed"].as_str().unwrap_or_default();
        let signed =
            json!({"bundle": body, "sig": keys::encode(&keys::sign(seed, message.as_bytes()))});
        signed.to_string().into_bytes()
    }

    pub(crate) fn bundle_with(edit: impl FnOnce(&mut Value)) -> Bundle {
        match Bundle::from_json(&signed_bundle(edit), &root()) {
            Ok(bundle) => bundle,
            Err(problem) => panic!("a re-signed bundle reads: {problem}"),
        }
    }

    fn at(text: &str) -> Timestamp {
        Timestamp::parse(text).unwrap_or(Timestamp::from_millis(0))
    }

    #[test]
    fn reads_the_vectors_bundle_and_refuses_the_tampered_and_misdirected_ones() {
        let vectors = vectors();
        let raw = vectors["bundle"]["signed"].to_string();
        let Ok(bundle) = Bundle::from_json(raw.as_bytes(), &root()) else {
            panic!("the vectors' bundle reads");
        };
        assert_eq!(bundle.seq, 7);
        assert!(bundle.key("rk_88821f91fedc9c5feab4dcedc8de5610").is_some());
        assert!(bundle.revokes_serial("17") && !bundle.revokes_serial("1842003"));
        let revoked = HomeId::from_id("home_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert!(revoked.is_some_and(|home| bundle.revokes_home(&home)));
        assert_eq!(bundle.raw(), raw.as_bytes());
        for case in ["tampered", "signedByPassKey"] {
            let raw = vectors["bundle"][case].to_string();
            assert_eq!(
                Bundle::from_json(raw.as_bytes(), &root()).err(),
                Some(BundleProblem::Signature),
                "{case}"
            );
        }
    }

    #[test]
    fn lasts_to_its_expiry_and_never_more_than_seven_days() {
        let bundle = bundle_with(|_| {});
        assert_eq!(bundle.lapses_at(), at("2026-12-07T14:00:00.000Z"));
        assert!(bundle.current_at(at("2026-12-07T13:59:59.999Z")));
        assert!(!bundle.current_at(at("2026-12-07T14:00:00.000Z")));
        // In force from its issue, not before.
        assert!(bundle.current_at(at("2026-11-30T14:00:00.000Z")));
        assert!(!bundle.current_at(at("2026-11-30T13:59:59.999Z")));
        let long = bundle_with(|body| body["expiresAt"] = json!("2027-01-01T00:00:00.000Z"));
        assert_eq!(long.lapses_at(), at("2026-12-07T14:00:00.000Z"));
        let short = bundle_with(|body| body["expiresAt"] = json!("2026-12-01T00:00:00.000Z"));
        assert_eq!(short.lapses_at(), at("2026-12-01T00:00:00.000Z"));
    }

    #[test]
    fn refuses_anything_but_the_protocols_shape() {
        let edits: Vec<(&str, Edit)> = vec![
            ("v", Box::new(|body| body["v"] = json!(2))),
            (
                "seq",
                Box::new(|body| body["seq"] = json!(9_007_199_254_740_992_u64)),
            ),
            ("seq", Box::new(|body| body["seq"] = json!(-1))),
            ("seq", Box::new(|body| body["seq"] = json!(1.5))),
            (
                "expiresAt",
                Box::new(|body| body["expiresAt"] = json!("2026-11-30T14:00:00.000Z")),
            ),
            (
                "issuedAt",
                Box::new(|body| body["issuedAt"] = json!("yesterday")),
            ),
            (
                "kid",
                Box::new(|body| body["keys"][0]["kid"] = json!("k".repeat(MAX_KID + 1))),
            ),
            (
                "key",
                Box::new(|body| body["keys"][0]["key"] = json!("AAAA")),
            ),
            (
                "small-order key",
                Box::new(|body| {
                    let mut identity = [0u8; 32];
                    identity[0] = 1;
                    body["keys"][0]["key"] = json!(keys::encode(&identity));
                }),
            ),
            (
                "window",
                Box::new(|body| body["keys"][0]["until"] = json!("2026-10-01T00:00:00.000Z")),
            ),
            (
                "empty window",
                Box::new(|body| body["keys"][0]["until"] = json!("2026-11-01T00:00:00.000Z")),
            ),
            (
                "missing",
                Box::new(|body| body["revoked"] = json!({"homes": []})),
            ),
            (
                "duplicate kid",
                Box::new(|body| {
                    let key = body["keys"][0].clone();
                    body["keys"] = json!([key.clone(), key]);
                }),
            ),
            (
                "homes",
                Box::new(|body| body["revoked"]["homes"] = json!(["home_x"])),
            ),
            (
                "serials",
                Box::new(|body| body["revoked"]["serials"] = json!(["-17"])),
            ),
        ];
        for (field, edit) in edits {
            let result = Bundle::from_json(&signed_bundle(|body| edit(body)), &root());
            assert!(
                matches!(result, Err(BundleProblem::Malformed(_))),
                "{field}: {result:?}"
            );
        }
        assert_eq!(
            Bundle::from_json(&vec![b' '; MAX_BYTES + 1], &root()).err(),
            Some(BundleProblem::TooLarge)
        );
        assert!(matches!(
            Bundle::from_json(b"{}", &root()),
            Err(BundleProblem::Malformed(_))
        ));
        // A known field twice is refused, so no reader can see a different bundle from the one checked.
        let twice = String::from_utf8_lossy(&signed_bundle(|_| {})).replacen(
            "\"seq\":7",
            "\"seq\":7,\"seq\":7",
            1,
        );
        assert!(matches!(
            Bundle::from_json(twice.as_bytes(), &root()),
            Err(BundleProblem::Malformed(_))
        ));
    }

    #[test]
    fn ignores_fields_it_does_not_know_but_checks_the_signature_over_them() {
        let raw = signed_bundle(|body| {
            body["revoked"]["keys"] = json!(["FaYgzpL_idkt2xkl1KQXmH5dcHBffTR6jEfZ3L2XMAw"]);
            body["regions"] = json!(["eu"]);
            body["keys"][0]["note"] = json!({"rotated": true});
        });
        let Ok(bundle) = Bundle::from_json(&raw, &root()) else {
            panic!("a bundle with fields added reads");
        };
        assert_eq!(bundle.seq, 7);
        let mut outer: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
        outer["served"] = json!("by a CDN");
        assert!(Bundle::from_json(outer.to_string().as_bytes(), &root()).is_ok());
        // The unknown field is signed like the rest: changing it breaks the signature.
        let tampered =
            String::from_utf8_lossy(&raw).replace("\"rotated\":true", "\"rotated\":false");
        assert_eq!(
            Bundle::from_json(tampered.as_bytes(), &root()).err(),
            Some(BundleProblem::Signature)
        );
    }

    #[tokio::test]
    async fn keeps_only_newer_current_bundles_and_stores_them_before_use() {
        let Ok(folder) = tempfile::tempdir() else {
            panic!("a temporary folder");
        };
        let path = folder.path().join("trust.json");
        let now = at("2026-12-01T09:00:00.000Z");
        let (trust, problem) = Trust::open(root(), path.clone());
        assert!(problem.is_none() && trust.held().is_none());
        let mut heard = trust.subscribe();

        let seven = signed_bundle(|_| {});
        assert_eq!(
            trust.offer(seven.clone(), now).await.ok(),
            Some(Offer::Accepted { seq: 7 })
        );
        assert_eq!(std::fs::read(&path).ok(), Some(seven.clone()));
        assert!(heard.has_changed().unwrap_or(false));
        assert_eq!(
            heard.borrow_and_update().as_ref().map(|bundle| bundle.seq),
            Some(7)
        );

        assert_eq!(
            trust.offer(seven, now).await.ok(),
            Some(Offer::Stale {
                held: 7,
                offered: 7
            })
        );
        let six = signed_bundle(|body| body["seq"] = json!(6));
        assert_eq!(
            trust.offer(six, now).await.ok(),
            Some(Offer::Stale {
                held: 7,
                offered: 6
            })
        );
        let lapsed = signed_bundle(|body| {
            body["seq"] = json!(8);
            body["expiresAt"] = json!("2026-12-01T08:59:59.999Z");
        });
        assert!(matches!(
            trust.offer(lapsed, now).await,
            Err(TrustError::Lapsed(_))
        ));
        // A bundle issued ahead of the clock isn't held for later; once in force, it's taken.
        let ahead = signed_bundle(|body| {
            body["seq"] = json!(8);
            body["issuedAt"] = json!("2026-12-01T10:00:00.000Z");
        });
        assert!(matches!(
            trust.offer(ahead.clone(), now).await,
            Err(TrustError::NotYet(_))
        ));
        assert_eq!(trust.held().map(|bundle| bundle.seq), Some(7));
        assert!(trust.current(now).is_some());
        let forged = String::from_utf8_lossy(&signed_bundle(|body| body["seq"] = json!(9)))
            .replace("\"seq\":9", "\"seq\":10");
        assert!(matches!(
            trust.offer(forged.into_bytes(), now).await,
            Err(TrustError::Bundle(BundleProblem::Signature))
        ));
        assert_eq!(trust.held().map(|bundle| bundle.seq), Some(7));
        assert!(trust.current(now).is_some());
        assert!(trust.current(at("2026-12-08T00:00:00.000Z")).is_none());

        // A restart starts from what was stored; nothing but the bundle is left in the folder.
        let (again, problem) = Trust::open(root(), path.clone());
        assert!(problem.is_none());
        assert_eq!(again.held().map(|bundle| bundle.seq), Some(7));
        let files = std::fs::read_dir(folder.path())
            .map(|entries| entries.count())
            .unwrap_or(0);
        assert_eq!(files, 1);
        // The bundle that was ahead is taken once its issue comes round.
        assert_eq!(
            trust
                .offer(ahead, at("2026-12-01T10:00:00.000Z"))
                .await
                .ok(),
            Some(Offer::Accepted { seq: 8 })
        );
    }

    #[tokio::test]
    async fn starts_without_a_bundle_it_cannot_trust_and_says_why() {
        let Ok(folder) = tempfile::tempdir() else {
            panic!("a temporary folder");
        };
        let path = folder.path().join("trust.json");
        let _ = std::fs::write(&path, b"not json");
        let (trust, problem) = Trust::open(root(), path.clone());
        assert!(trust.held().is_none());
        assert!(matches!(problem, Some(LoadError::Invalid { .. })));
        let other_root = key("signing");
        let _ = std::fs::write(&path, signed_bundle(|_| {}));
        let (trust, problem) = Trust::open(other_root, path.clone());
        assert!(trust.held().is_none());
        assert!(matches!(
            problem,
            Some(LoadError::Invalid {
                problem: BundleProblem::Signature,
                ..
            })
        ));
        // A bundle that can't be stored isn't used.
        let unwritable = folder.path().join("missing").join("trust.json");
        let (trust, _) = Trust::open(root(), unwritable);
        let result = trust
            .offer(signed_bundle(|_| {}), at("2026-12-01T09:00:00.000Z"))
            .await;
        assert!(matches!(result, Err(TrustError::Store(_))));
        assert!(trust.held().is_none());
        let (_, problem) = Trust::open(root(), folder.path().to_path_buf());
        assert!(matches!(problem, Some(LoadError::Read { .. })));
    }
}
