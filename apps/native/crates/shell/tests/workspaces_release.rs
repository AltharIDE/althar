//! `apps/desktop/tests/main/workspaces/hostReleaseKey.test.ts` ('the pinned host release key'), with the published
//! host-v0.1.0 manifest the desktop keeps as a fixture, and then what the TS has no test of, made with keys of the test's
//! own as node:crypto would: a manifest signed, found in a listing, passed over for its API, and a worker's. (The other
//! file the task named, `release.test.ts`, tests the desktop's notarization and update-feed scripts, not this module.)

use std::cell::RefCell;

use althar_shell::workspaces::release::{
    Fetch, HOST_RELEASE_KEYS, Product, ReleaseProblem, ReleaseSource, Response, WorkerRelease,
    authenticate_release, find_newest_release, find_release, find_worker_release, newest_host_version,
    worker_release,
};
use althar_shell::workspaces::run::Cancel;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use serde_json::{Value, json};

const NOW: i64 = 1_795_000_000_000; // 2026-11-18, in milliseconds

fn pinned() -> Vec<String> {
    HOST_RELEASE_KEYS
        .iter()
        .map(|key| (*key).to_owned())
        .collect()
}

fn fixture() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../desktop/tests/fixtures/althar-host-0.1.0-linux-x64.json"
    ))
    .expect("the published manifest")
}

fn at_24_nov() -> i64 {
    "2026-11-24T00:00:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_millisecond()
}

#[test]
fn verifies_the_published_host_v0_1_0_manifest() {
    let release =
        authenticate_release(&fixture(), &pinned(), "x64", at_24_nov(), Product::Host).unwrap();
    assert_eq!(release.version, "0.1.0");
    assert_eq!(
        release.url,
        "https://github.com/AltharIDE/althar/releases/download/host-v0.1.0/althar-host-0.1.0-linux-x64.tar.gz"
    );
    assert_eq!(release.key, HOST_RELEASE_KEYS[0]);
}

#[test]
fn rejects_the_manifest_for_another_architecture() {
    assert_eq!(
        authenticate_release(&fixture(), &pinned(), "arm64", at_24_nov(), Product::Host),
        Err(ReleaseProblem::ReleaseRejected)
    );
}

/// A key of the test's own, with what signs for it.
struct Signer {
    pair: Ed25519KeyPair,
    pem: String,
    id: String,
}

fn signer() -> Signer {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let mut der = vec![
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    ];
    der.extend_from_slice(pair.public_key().as_ref());
    let pem = format!(
        "-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----\n",
        STANDARD.encode(&der)
    );
    let id = digest(&SHA256, &der)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Signer { pair, pem, id }
}

fn manifest(arch: &str, product: Option<&str>, api: i64, version: &str, expires: &str) -> Value {
    let mut value = json!({
        "format": 1, "version": version, "platform": "linux", "arch": arch, "apiVersion": api,
        "storage": "7".repeat(64), "publishedAt": "2026-11-17T00:00:00Z", "expiresAt": expires,
        "archive": { "url": format!("https://example.com/{version}.tar.gz"), "sha256": "a".repeat(64), "bytes": 10 },
        "unpackedBytes": 20,
    });
    if let Some(product) = product {
        value["product"] = json!(product);
        value["base"] = json!({ "url": "https://example.com/base.tar.gz", "sha256": "b".repeat(64), "bytes": 5, "unpackedBytes": 6 });
    }
    value
}

fn sign(who: &Signer, manifest: &Value) -> Vec<u8> {
    let payload = serde_json::to_vec(manifest).unwrap();
    let signature = who.pair.sign(&payload);
    serde_json::to_vec(&json!({
        "format": 1, "keyId": who.id,
        "payload": URL_SAFE_NO_PAD.encode(&payload), "signature": URL_SAFE_NO_PAD.encode(signature.as_ref()),
    }))
    .unwrap()
}

#[test]
fn authenticates_a_manifest_signed_under_a_pinned_key_and_nothing_else() {
    let who = signer();
    let keys = vec![who.pem.clone()];
    let good = sign(
        &who,
        &manifest("x64", None, 3, "1.2.3", "2027-01-01T00:00:00Z"),
    );
    let release = authenticate_release(&good, &keys, "x64", NOW, Product::Host).unwrap();
    assert_eq!(
        (
            release.version.as_str(),
            release.api_version,
            release.bytes,
            release.unpacked_bytes
        ),
        ("1.2.3", 3, 10, 20)
    );
    assert_eq!(release.envelope, good);
    assert!(release.base.is_none());
    // Another key, a changed byte, a stale manifest and a worker's ask of a host's manifest are each refused.
    assert!(authenticate_release(&good, &[signer().pem], "x64", NOW, Product::Host).is_err());
    let mut changed: Value = serde_json::from_slice(&good).unwrap();
    let payload = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&manifest("x64", None, 4, "1.2.3", "2027-01-01T00:00:00Z")).unwrap(),
    );
    changed["payload"] = json!(payload);
    assert!(
        authenticate_release(
            &serde_json::to_vec(&changed).unwrap(),
            &keys,
            "x64",
            NOW,
            Product::Host
        )
        .is_err()
    );
    let late = NOW + 400 * 86_400_000;
    assert!(authenticate_release(&good, &keys, "x64", late, Product::Host).is_err());
    assert!(authenticate_release(&good, &keys, "x64", NOW, Product::Worker).is_err());
    assert!(authenticate_release(&good, &[], "x64", NOW, Product::Host).is_err());
}

#[test]
fn reads_a_workers_base_only_for_a_worker() {
    let who = signer();
    let keys = vec![who.pem.clone()];
    let bytes = sign(
        &who,
        &manifest("x64", Some("worker"), 1, "1.0.0", "2027-01-01T00:00:00Z"),
    );
    let worker = authenticate_release(&bytes, &keys, "x64", NOW, Product::Worker).unwrap();
    assert_eq!(worker.base.unwrap().url, "https://example.com/base.tar.gz");
    assert!(authenticate_release(&bytes, &keys, "x64", NOW, Product::Host).is_err());
}

/// A fake network: addresses to bodies, and each asked address kept.
struct Net {
    pages: Vec<(String, Vec<u8>)>,
    asked: RefCell<Vec<String>>,
}

impl Net {
    fn fetch(&self) -> impl Fn(&str, &Cancel) -> Result<Response, String> + '_ {
        |url, _| {
            self.asked.borrow_mut().push(url.to_owned());
            Ok(match self.pages.iter().find(|(at, _)| at == url) {
                Some((_, body)) => Response {
                    status: 200,
                    body: body.clone(),
                },
                None => Response {
                    status: 404,
                    body: Vec::new(),
                },
            })
        }
    }
}

const LISTING: &str = "https://api.github.com/repos/AltharIDE/althar/releases?per_page=100";

fn listing(releases: Value) -> (String, Vec<u8>) {
    (LISTING.to_owned(), serde_json::to_vec(&releases).unwrap())
}

fn release_json(tag: &str, assets: &[(&str, &str)]) -> Value {
    json!({
        "tag_name": tag, "draft": false, "prerelease": false,
        "assets": assets.iter().map(|(name, url)| json!({ "name": name, "browser_download_url": url })).collect::<Vec<_>>(),
    })
}

#[test]
fn finds_the_newest_release_that_serves_the_api_and_says_when_only_newer_ones_do() {
    let who = signer();
    let keys = vec![who.pem.clone()];
    let net = Net {
        pages: vec![
            listing(json!([
                release_json(
                    "host-v2.0.0",
                    &[("althar-host-linux-x64.json", "https://m/2")]
                ),
                release_json("v9.9.9", &[]),
                release_json(
                    "host-v1.0.0",
                    &[("althar-host-linux-x64.json", "https://m/1")]
                ),
            ])),
            (
                "https://m/2".to_owned(),
                sign(
                    &who,
                    &manifest("x64", None, 2, "2.0.0", "2027-01-01T00:00:00Z"),
                ),
            ),
            (
                "https://m/1".to_owned(),
                sign(
                    &who,
                    &manifest("x64", None, 1, "1.0.0", "2027-01-01T00:00:00Z"),
                ),
            ),
        ],
        asked: RefCell::default(),
    };
    let fetch = net.fetch();
    let source = ReleaseSource {
        keys: &keys,
        manifest: None,
        fetch: &fetch as Fetch,
        now: Some(NOW),
    };
    let cancel = Cancel::new();
    assert_eq!(
        find_release("x64", &source, &cancel, None).unwrap().version,
        "2.0.0"
    );
    // An update is told of the newest, though this app speaks an older API, so it can refuse it and say why.
    let newest = find_newest_release("x64", &source, &cancel).unwrap();
    assert_eq!((newest.version.as_str(), newest.api_version), ("2.0.0", 2));
    assert_eq!(
        find_release("x64", &source, &cancel, Some(1))
            .unwrap()
            .version,
        "1.0.0"
    );
    assert_eq!(
        find_release("x64", &source, &cancel, Some(0)),
        Err(ReleaseProblem::NeedsNewerApp)
    );
    assert_eq!(
        find_release("arm64", &source, &cancel, None),
        Err(ReleaseProblem::NoRelease)
    );
    assert_eq!(
        find_worker_release("x64", &source, &cancel)
            .unwrap()
            .version,
        "2.0.0"
    );
    assert_eq!(
        newest_host_version(&source, &cancel).unwrap().as_deref(),
        Some("2.0.0")
    );
    assert_eq!(
        ReleaseProblem::NeedsNewerApp.message(),
        althar_words::words().main.app.release.needs_newer_app
    );
}

#[test]
fn says_whether_the_newest_release_can_add_a_worker() {
    let who = signer();
    let keys = vec![who.pem.clone()];
    let all = [
        ("althar-worker.sh", "https://m/w.sh"),
        ("althar-host-release.pub", "https://m/k"),
        ("althar-host-linux-x64.json", "https://m/json"),
    ];
    let net = Net {
        pages: vec![
            listing(json!([
                release_json(
                    "host-v0.1.0",
                    &[("althar-host-linux-x64.json", "https://m/old")]
                ),
                release_json("host-v0.2.0", &all),
            ])),
            (
                "https://m/json".to_owned(),
                sign(
                    &who,
                    &manifest("x64", None, 1, "0.2.0", "2027-01-01T00:00:00Z"),
                ),
            ),
        ],
        asked: RefCell::default(),
    };
    let fetch = net.fetch();
    let source = ReleaseSource {
        keys: &keys,
        manifest: None,
        fetch: &fetch as Fetch,
        now: Some(NOW),
    };
    assert_eq!(
        worker_release(&source, &Cancel::new()).unwrap(),
        WorkerRelease::Ready {
            version: "0.2.0".to_owned(),
            base: "https://github.com/AltharIDE/althar/releases/download/host-v0.2.0".to_owned()
        }
    );
    let before = Net {
        pages: vec![listing(json!([release_json("host-v0.1.0", &[])]))],
        asked: RefCell::default(),
    };
    let fetch = before.fetch();
    let source = ReleaseSource {
        keys: &keys,
        manifest: None,
        fetch: &fetch as Fetch,
        now: Some(NOW),
    };
    let WorkerRelease::None { newest, why } = worker_release(&source, &Cancel::new()).unwrap()
    else {
        panic!()
    };
    assert_eq!(newest.as_deref(), Some("0.1.0"));
    assert_eq!(
        why,
        "host-v0.1.0 publishes no althar-worker.sh, althar-host-release.pub, althar-host-linux-x64.json: it came before workers."
    );
}

#[test]
fn reads_a_manifest_given_whole_as_a_data_address() {
    let read = |url: &str| althar_shell::workspaces::release::fetch(url, &Cancel::new());
    let answer = read("data:application/json;base64,eyJhIjoxfQ==").unwrap();
    assert_eq!((answer.status, answer.body), (200, b"{\"a\":1}".to_vec()));
    assert!(read("data:application/json;base64,not base64").is_err());
}
