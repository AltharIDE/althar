//! Releases and their archives, taken and refused as the TypeScript host does: its vectors
//! (apps/host/tests/vectors/releaseVectors.test.ts). And getting one over a network that fails.

#![cfg(target_os = "linux")]

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use althar_rt_host::config::error::Code;
use althar_rt_host::updates::archive::{extract_release, inspect_archive};
use althar_rt_host::updates::fetch::{Answer, Fetches, download_release, update_bytes};
use althar_rt_host::updates::info::storage;
use althar_rt_host::updates::release::{
    Arch, Archive, Holds, ReleasePolicy, authenticate_release, compare_versions, release_identity,
    verify_release,
};
use althar_web::{Unanswered, Web, Why};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use flate2::read::GzDecoder;
use futures_util::future::BoxFuture;
use serde::Deserialize;
use url::Url;

#[derive(Deserialize)]
struct Vectors {
    storage: String,
    now: i64,
    key: String,
    envelopes: Vec<Signed>,
    archives: Vec<Packed>,
}

#[derive(Deserialize)]
struct Signed {
    envelope: String,
    keys: Option<Vec<String>>,
    authentic: Option<String>,
    verified: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Packed {
    archive: String,
    files: u64,
    unpacked_bytes: u64,
    holds: Option<BTreeMap<String, (String, u32)>>,
}

fn vectors() -> Vectors {
    serde_json::from_str(include_str!("vectors/releases.json")).unwrap()
}

#[test]
fn a_profile_is_the_same_storage_to_both_hosts() {
    assert_eq!(storage(), vectors().storage);
}

#[test]
fn a_release_is_taken_as_the_typescript_takes_it() {
    let vectors = vectors();
    for signed in vectors.envelopes {
        let keys = signed.keys.unwrap_or_else(|| vec![vectors.key.clone()]);
        let bytes = signed.envelope.as_bytes();
        let authentic = authenticate_release(bytes, &keys, Arch::X64);
        let authentic = authentic.ok().map(|release| release.id);
        assert_eq!(authentic, signed.authentic, "{}", signed.envelope);
        let policy = ReleasePolicy {
            keys: &keys,
            now: vectors.now,
            arch: Arch::X64,
            minimum_sequence: 1,
            installed_version: "0.1.0",
        };
        let verified = verify_release(bytes, &policy);
        assert_eq!(verified.is_ok(), signed.verified, "{}", signed.envelope);
    }
    assert!(authenticate_release(&[b' '; 65_537], &[vectors.key], Arch::X64).is_err());
    assert!(release_identity("").is_err());
    assert!(compare_versions("1.2", "1.2.0").is_eq());
    assert!(compare_versions("1.2.1", "1.2").is_gt());
    assert!(compare_versions("1.9.0", "1.10.0").is_lt());
}

fn files_of(
    folder: &Path,
    under: &Path,
    files: &mut BTreeMap<String, (String, u32)>,
) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let mode = fs::metadata(&path)?.permissions().mode() & 0o777;
        if path.is_dir() {
            assert_eq!(mode, 0o700, "{path:?}");
            files_of(&path, under, files)?;
        } else {
            let name = path.strip_prefix(under).unwrap().to_str().unwrap();
            files.insert(name.to_owned(), (fs::read_to_string(&path)?, mode));
        }
    }
    Ok(())
}

#[test]
fn an_archive_is_unpacked_or_refused_as_the_typescript_does() {
    for (at, packed) in vectors().archives.into_iter().enumerate() {
        let root = tempfile::tempdir().unwrap();
        let (archive, folder) = (root.path().join("release.tar"), root.path().join("stage"));
        let bytes = STANDARD.decode(packed.archive).unwrap();
        let mut plain = Vec::new();
        std::io::copy(&mut GzDecoder::new(&bytes[..]), &mut plain).unwrap();
        fs::write(&archive, plain).unwrap();
        let holds = Holds {
            files: packed.files,
            unpacked_bytes: packed.unpacked_bytes,
        };
        let taken = extract_release(&archive, &folder, holds);
        let Some(expected) = packed.holds else {
            let code = taken.expect_err(&format!("archive {at}")).code;
            assert_eq!(code, Code::ReleaseRejected);
            continue;
        };
        taken.unwrap_or_else(|error| panic!("archive {at}: {error}"));
        let mut files = BTreeMap::new();
        files_of(&folder, &folder, &mut files).unwrap();
        assert_eq!(files, expected, "archive {at}");
        // Never over what is there.
        assert!(extract_release(&archive, &folder, holds).is_err());
    }
}

#[test]
fn an_archive_is_never_read_through_a_link_nor_where_it_is_cut_short() {
    let root = tempfile::tempdir().unwrap();
    let archive = root.path().join("release.tar");
    let mut tar = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(600);
    header.set_mode(0o600);
    tar.append_data(&mut header, "a", &[7; 600][..]).unwrap();
    let bytes = tar.into_inner().unwrap();
    let holds = Holds {
        files: 1,
        unpacked_bytes: 600,
    };
    fs::write(&archive, &bytes).unwrap();
    inspect_archive(&archive, holds).unwrap();
    std::os::unix::fs::symlink(&archive, root.path().join("linked")).unwrap();
    assert!(inspect_archive(&root.path().join("linked"), holds).is_err());
    fs::write(&archive, &bytes[..900]).unwrap();
    assert!(inspect_archive(&archive, holds).is_err());
    fs::write(&archive, "malformed").unwrap();
    assert!(inspect_archive(&archive, holds).is_err());
}

/// What a network answers, one request after another.
struct Plays(
    Mutex<VecDeque<Result<Answer, Unanswered>>>,
    Mutex<Vec<String>>,
);

impl Plays {
    fn of(answers: impl IntoIterator<Item = Result<Answer, Unanswered>>) -> Self {
        Self(Mutex::new(answers.into_iter().collect()), Mutex::default())
    }

    fn asked(&self) -> Vec<String> {
        self.1.lock().unwrap().clone()
    }
}

impl Fetches for Plays {
    fn get(&self, url: Url) -> BoxFuture<'_, Result<Answer, Unanswered>> {
        self.1.lock().unwrap().push(url.to_string());
        let answer = self.0.lock().unwrap().pop_front();
        Box::pin(async move { answer.expect("asked no more") })
    }
}

fn gone(why: Why) -> Unanswered {
    let said = "made up".to_owned();
    Unanswered { why, said }
}

fn answers(status: u16, pieces: Vec<Result<&'static [u8], Why>>) -> Result<Answer, Unanswered> {
    let pieces = pieces
        .into_iter()
        .map(|piece| piece.map(<[u8]>::to_vec).map_err(gone));
    Ok(Answer {
        status,
        location: None,
        length: None,
        left: None,
        body: Box::pin(futures_util::stream::iter(pieces.collect::<Vec<_>>())),
    })
}

const URL: &str = "https://releases.example/host.json";

/// What a get of an address came to: what it held, or the line it failed with.
async fn got(plays: &Plays) -> Result<Vec<u8>, String> {
    let got = update_bytes(URL, 8, plays).await;
    got.map_err(|error| error.message.into_owned())
}

#[tokio::test(start_paused = true)]
async fn what_may_pass_is_tried_again_and_the_rest_is_said_once() {
    let kept = "The installed release is unchanged.";
    let plays = Plays::of([
        Err(gone(Why::Lookup)),
        answers(503, vec![]),
        answers(200, vec![Ok(b"held"), Ok(b"all")]),
    ]);
    let before = tokio::time::Instant::now();
    assert_eq!(got(&plays).await.unwrap(), b"heldall");
    assert_eq!(before.elapsed(), Duration::from_secs(5));

    let three = || (0..3).map(|_| Err(gone(Why::Connect)));
    let said = format!("Couldn’t connect to releases.example. {kept}");
    assert_eq!(got(&Plays::of(three())).await, Err(said));
    let slow = (0..3).map(|_| Err(gone(Why::Slow)));
    let said = format!("releases.example took too long to answer. {kept}");
    assert_eq!(got(&Plays::of(slow)).await, Err(said));

    let refused = |status: u16, left: Option<&str>| {
        let mut answer = answers(status, vec![]).ok().unwrap();
        answer.left = left.map(str::to_owned);
        Plays::of([Ok(answer)])
    };
    let said = format!("releases.example answered with HTTP 404. {kept}");
    assert_eq!(got(&refused(404, None)).await, Err(said));
    let said = format!("releases.example answered with HTTP 403. {kept}");
    assert_eq!(got(&refused(403, Some("1"))).await, Err(said));
    let said = format!(
        "releases.example is limiting requests from this computer. Try again in an hour. {kept}"
    );
    assert_eq!(got(&refused(403, Some("0"))).await, Err(said.clone()));
    assert_eq!(got(&refused(429, None)).await, Err(said));

    let partway = Plays::of([answers(200, vec![Ok(b"half"), Err(Why::Connect)])]);
    let said = format!("The download from releases.example stopped partway. {kept}");
    assert_eq!(got(&partway).await, Err(said));
}

#[tokio::test(start_paused = true)]
async fn no_more_than_it_may_be_is_taken_and_only_from_an_https_address() {
    let said = "What releases.example sent isn’t an update this host takes. The installed release is unchanged.";
    let too_long = Plays::of([answers(200, vec![Ok(b"more than"), Ok(b" eight")])]);
    assert_eq!(got(&too_long).await, Err(said.to_owned()));
    for length in ["9", "-1", "1e1", ""] {
        let mut answer = answers(200, vec![Ok(b"held")]).ok().unwrap();
        answer.length = Some(length.to_owned());
        assert_eq!(got(&Plays::of([Ok(answer)])).await, Err(said.to_owned()));
    }
    let sends = |to: &str| {
        let mut answer = answers(302, vec![]).ok().unwrap();
        answer.location = Some(to.to_owned());
        Ok(answer)
    };
    for to in [
        "http://releases.example/",
        "https://me@releases.example/",
        "file:///etc/passwd",
    ] {
        assert_eq!(got(&Plays::of([sends(to)])).await, Err(said.to_owned()));
    }
    let round = Plays::of((0..6).map(|_| sends("/again")));
    assert_eq!(got(&round).await, Err(said.to_owned()));
    let on = Plays::of([
        sends("//objects.example/it?signed=1"),
        answers(200, vec![Ok(b"held")]),
    ]);
    assert_eq!(got(&on).await.unwrap(), b"held");
    assert_eq!(on.asked(), [URL, "https://objects.example/it?signed=1"]);
    assert!(
        update_bytes("http://releases.example/", 8, &Plays::of([]))
            .await
            .is_err()
    );
}

#[tokio::test(start_paused = true)]
async fn an_archive_that_isnt_the_one_named_is_gone_again() {
    let root = tempfile::tempdir().unwrap();
    let to = root.path().join("release.tar.gz");
    let mut archive = Archive {
        url: URL.to_owned(),
        sha256: "0".repeat(64),
        bytes: 4,
    };
    let once = || Plays::of([answers(200, vec![Ok(b"he"), Ok(b"ld")])]);
    let refused = download_release(&archive, &to, &once(), &mut |_| {}).await;
    assert_eq!(refused.unwrap_err().code, Code::ReleaseRejected);
    assert!(!to.exists());

    let sum = ring::digest::digest(&ring::digest::SHA256, b"held");
    archive.sha256 = sum
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let mut heard = Vec::new();
    let taken = download_release(&archive, &to, &once(), &mut |bytes| heard.push(bytes)).await;
    taken.unwrap();
    assert_eq!(heard, [2, 4]);
    assert_eq!(fs::read(&to).unwrap(), b"held");
    assert_eq!(
        fs::metadata(&to).unwrap().permissions().mode() & 0o777,
        0o600
    );
    // Never over what is there.
    let again = download_release(&archive, &to, &once(), &mut |_| {}).await;
    assert_eq!(again.unwrap_err().code, Code::UpdateUnavailable);
    assert_eq!(fs::read(&to).unwrap(), b"held");
}

#[tokio::test]
async fn a_name_nobody_has_and_a_port_nobody_answers_are_told_apart() {
    let web = Web::new(althar_web::Proxies::none());
    let why = async |url: &str| {
        let got = web.get(Url::parse(url).unwrap()).await;
        got.err().unwrap().why
    };
    assert_eq!(why("https://althar.invalid/").await, Why::Lookup);
    let unheard = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = unheard.local_addr().unwrap().port();
    drop(unheard);
    assert_eq!(
        why(&format!("https://127.0.0.1:{port}/")).await,
        Why::Connect
    );
}
