//! A worker's joining: the workspace's authority, as its profile keeps it, and its one-time codes (packages/runtime/tests/api/
//! workerWorkspace/workerAuthority.test.ts, workerWorkspaceCodes.test.ts).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::clock::SteppedClock;
use althar_rt_reach::certificates::{der_of, issued_by};
use althar_rt_reach::encoded::{base64url, bytes};
use althar_rt_workers::WorkersError;
use althar_rt_workers::authority::{Authority, SERVER_NAME, key_fingerprint, worker_key};
use althar_rt_workers::codes::{Answer, Codes, Grant};
use rcgen::{KeyPair, PublicKeyData};
use serde_json::{Value, json};
use x509_parser::prelude::{FromDer, X509Certificate};

const NOW: i64 = 1_796_115_600_000;

fn spki() -> Vec<u8> {
    KeyPair::generate().unwrap().subject_public_key_info()
}

#[test]
fn the_authority_is_made_once_kept_as_every_release_keeps_it_and_signs_a_workers_key() {
    let profile = tempfile::tempdir().unwrap();
    let made = Authority::of(profile.path(), NOW).unwrap();
    let kept = std::fs::read(profile.path().join("workers/authority.json")).unwrap();
    let kept: Value = serde_json::from_slice(&kept).unwrap();
    assert_eq!(kept["version"], 1);
    assert_eq!(kept["home"]["certificate"], made.serves.certificate);
    let again = Authority::of(profile.path(), NOW + 1).unwrap();
    assert_eq!(again.certificate(), made.certificate());

    let authority = der_of(made.certificate().as_bytes()).unwrap();
    let serves = der_of(made.serves.certificate.as_bytes()).unwrap();
    assert!(issued_by(&serves, &authority).unwrap());
    let key = spki();
    let id = format!("wrk_{}", "a".repeat(32));
    let signed = made.issue(&worker_key(&key).unwrap(), &id, NOW).unwrap();
    let signed = der_of(signed.as_bytes()).unwrap();
    assert!(issued_by(&signed, &authority).unwrap());
    let (_, certificate) = X509Certificate::from_der(&signed).unwrap();
    // A client's, of that key, by its worker's ID, and no server's: it names no host.
    assert_eq!(certificate.public_key().raw, key);
    assert_eq!(certificate.subject().to_string(), format!("CN={id}"));
    let usage = certificate.extended_key_usage().unwrap().unwrap().value;
    assert!(usage.client_auth && !usage.server_auth);
    assert!(certificate.subject_alternative_name().unwrap().is_none());
    assert!(!certificate.is_ca());
    let (_, serves) = X509Certificate::from_der(&serves).unwrap();
    let names = serves.subject_alternative_name().unwrap().unwrap().value;
    assert_eq!(names.general_names.len(), 1);
    assert!(names.general_names[0].to_string().contains(SERVER_NAME));
}

#[test]
fn only_a_p256_key_is_read_as_a_workers() {
    let key = spki();
    assert!(worker_key(&key).is_ok());
    let off_its_curve = [&key[..90], &[key[90] ^ 1]].concat();
    let ed25519 = KeyPair::generate_for(&rcgen::PKCS_ED25519)
        .unwrap()
        .subject_public_key_info();
    for not in [
        &key[..90],
        &[&key[..], &[0]].concat(),
        &off_its_curve,
        &ed25519,
        b"",
    ] {
        let refused = worker_key(not).err().unwrap();
        assert!(refused.message.contains("P-256"), "{refused}");
    }
}

#[test]
fn an_authority_that_cant_be_read_is_said_so_and_left_as_it_is() {
    let profile = tempfile::tempdir().unwrap();
    Authority::of(profile.path(), NOW).unwrap();
    let path = profile.path().join("workers/authority.json");
    std::fs::write(&path, "{}").unwrap();
    let refused = Authority::of(profile.path(), NOW).unwrap_err();
    assert!(
        refused
            .message
            .contains("Move workers/authority.json aside")
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"{}");
}

struct Joining {
    codes: Codes,
    clock: SteppedClock,
    named: Arc<Mutex<Vec<String>>>,
}

fn joining() -> Joining {
    let (clock, named) = (SteppedClock::at(1000), Arc::<Mutex<Vec<String>>>::default());
    let names = named.clone();
    let enrolls = Arc::new(move |key: &[u8], name: &str| {
        if name == "refused" {
            return Err(WorkersError::new(
                althar_rt_workers::WorkersErrorCode::InvalidConfig,
                "No project takes this worker.",
            ));
        }
        names.lock().unwrap().push(name.to_owned());
        Ok(Grant {
            workspace_id: "home".to_owned(),
            worker_id: key_fingerprint(&worker_key(key)?),
            authority: "authority".to_owned(),
            certificate: "certificate".to_owned(),
            server_name: Grant::server_name(),
            port: 1,
            addresses: Vec::new(),
            relays: None,
        })
    });
    let codes = Codes::new("home".to_owned(), clock.shared(), enrolls);
    Joining {
        codes,
        clock,
        named,
    }
}

impl Joining {
    /// A code made, its token and its id.
    fn made(&self, name: &str) -> (String, String) {
        let made = self
            .codes
            .make(name, 7, vec!["a:1".to_owned()], b"der")
            .unwrap();
        let said = bytes(made.code.strip_prefix("althar-worker1.").unwrap()).unwrap();
        let said: Value = serde_json::from_slice(&said).unwrap();
        let expected = json!({ "homeId": "home", "addresses": ["a:1"], "port": 7, "authority": base64url(b"der"),
            "token": said["token"], "expiresAt": made.expires_at });
        assert_eq!(said, expected);
        (said["token"].as_str().unwrap().to_owned(), made.id)
    }

    fn asks(&self, from: &str, token: &str, key: &[u8], name: Option<&str>) -> Answer {
        let asked = json!({ "token": token, "publicKey": base64url(key), "name": name });
        self.codes.answer(from, asked.to_string().as_bytes())
    }
}

#[tokio::test]
async fn a_code_takes_one_worker_which_may_ask_again_for_a_reply_it_lost() {
    let joining = joining();
    let ((token, id), key) = (joining.made(" box "), spki());
    let granted = joining.asks("a", &token, &key, None);
    assert_eq!(
        (granted.status, &granted.body["homeId"]),
        (200, &json!("home"))
    );
    assert!(granted.body.get("relays").is_none());
    assert_eq!(joining.asks("a", &token, &key, Some("other")), granted);
    let another = joining.asks("a", &token, &spki(), None);
    assert_eq!(
        (another.status, another.body),
        (
            403,
            json!({ "message": "This code was used by another worker." })
        )
    );
    // Named as the code is, where it says no name; enrolled once.
    assert_eq!(*joining.named.lock().unwrap(), ["box"]);
    let worker = granted.body["workerId"].as_str().unwrap();
    let (second, second_id) = joining.made("box");
    joining.asks("a", &second, &key, Some(" its own "));
    assert_eq!(joining.named.lock().unwrap()[1], "its own");
    let mut joined = joining.codes.joined_with(worker);
    let mut both = vec![id, second_id];
    joined.sort();
    both.sort();
    assert_eq!(joined, both);
    // Over, it is refused to its own worker too, and forgotten in its time.
    joining.clock.advance(Duration::from_secs(600)).await;
    assert_eq!(joining.asks("a", &token, &key, None).status, 403);
    assert!(joining.codes.sweep());
    joining.clock.advance(Duration::from_secs(600)).await;
    assert!(!joining.codes.sweep() && joining.codes.joined_with(worker).is_empty());
}

#[tokio::test]
async fn what_isnt_an_enrollment_and_a_code_never_made_or_over_are_refused() {
    let joining = joining();
    let status = |raw: &str| joining.codes.answer("a", raw.as_bytes()).status;
    assert_eq!(
        (
            status("not json"),
            status(r#"{"token":1,"publicKey":"key"}"#)
        ),
        (400, 400)
    );
    assert_eq!(status(r#"{"token":"never","publicKey":"key"}"#), 403);
    // One the workspace can't take leaves its code for another try.
    let (token, _) = joining.made("");
    let refused = joining.asks("a", &token, &spki(), Some("refused"));
    assert_eq!(
        (refused.status, refused.body),
        (400, json!({ "message": "No project takes this worker." }))
    );
    assert_eq!(joining.asks("a", &token, b"no key", None).status, 400);
    assert_eq!(joining.asks("a", &token, &spki(), None).status, 200);
    assert_eq!(*joining.named.lock().unwrap(), ["Worker"]);
    let (token, _) = joining.made("late");
    joining.clock.advance(Duration::from_secs(600)).await;
    assert_eq!(joining.asks("a", &token, &spki(), None).status, 403);
}

#[tokio::test]
async fn an_address_asks_so_often_a_minute_and_so_many_codes_wait_at_once() {
    let joining = joining();
    for _ in 0..30 {
        assert_eq!(joining.codes.answer("a", b"{}").status, 400);
    }
    assert_eq!(joining.codes.answer("a", b"{}").status, 429);
    assert_eq!(joining.codes.answer("b", b"{}").status, 400);
    joining.clock.advance(Duration::from_millis(60_001)).await;
    assert_eq!(joining.codes.answer("a", b"{}").status, 400);
    // However many addresses ask, only so many are counted, and none is let ask uncounted.
    for one in 0..5000 {
        joining.codes.answer(&format!("many {one}"), b"{}");
    }
    assert_eq!(joining.codes.answer("one more", b"{}").status, 429);
    for _ in 0..16 {
        joining.made("one");
    }
    let refused = joining.codes.make("one", 7, Vec::new(), b"").unwrap_err();
    assert!(refused.message.starts_with("Too many codes are waiting."));
}
