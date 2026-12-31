//! The devices and the codes that pair one (packages/runtime/tests/api/clients/{clientIdentities,devicePairings}.test.ts):
//! what a proof, a claim and a code are good for, and how many there may be.

use std::sync::Arc;
use std::time::Duration;

use althar_domain::{MovePolicy, SeededRandom};
use althar_kit::clock::SteppedClock;
use althar_record::{Ledger, Making, Options, Store, set};
use althar_rt_reach::ReachError;
use althar_rt_reach::certificates::{Served, self_signed};
use althar_rt_reach::identities::{Challenge, ClientIdentities, Registration};
use althar_rt_reach::pairings::{Claim, DevicePairings, PhoneReach};
use althar_rt_store::{Instance, Reads};
use althar_wire::generated::{ClientRole, PairingStatus, RegisteredClient, RegisteredClientRole};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{SHA256, digest};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};

const NOW: i64 = 1_796_115_600_000;
const AT: &str = "2026-12-01T09:00:00.000Z";
const MINUTE: Duration = Duration::from_secs(60);

struct Home {
    clock: SteppedClock,
    identities: ClientIdentities,
    pairings: DevicePairings,
    _folder: tempfile::TempDir,
}

async fn home() -> Home {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(Options::file(folder.path().join("a.sqlite"))).unwrap();
    let clock = SteppedClock::at(NOW);
    let shared = clock.shared();
    let making = Making::random_by(
        Arc::new(move || shared.now_millis()),
        MovePolicy::refusing(),
        SeededRandom::new(1),
    );
    let ledger = Ledger::new(store.clone(), making, || {});
    let id = |prefix: &str| format!("{prefix}_{:032}", 1);
    let instance = Instance {
        workspace_id: id("home"),
        device_id: id("dev"),
        person_id: id("act"),
        system_id: id("act"),
        coordinator_id: id("act"),
    };
    let (device, person) = (instance.device_id.clone(), instance.person_id.clone());
    let made = ledger.write(None, move |writing| {
        writing.insert(&set!("devices"; "id" => device, "name" => "Mac".to_owned(), "created_at" => AT.to_owned()))?;
        writing.insert(&set!("actors"; "id" => person, "kind" => "person".to_owned(), "display_name" => "You".to_owned(), "created_at" => AT.to_owned()))
    });
    made.await.unwrap();
    let identities = ClientIdentities::new(ledger, Reads::new(store), instance, clock.shared());
    let pairings = DevicePairings::new(identities.clone(), clock.shared(), None);
    Home {
        clock,
        identities,
        pairings,
        _folder: folder,
    }
}

fn key(seed: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
}

fn text(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn hash(token: &str) -> String {
    let hashed = digest(&SHA256, token.as_bytes());
    hashed
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn token(seed: u8) -> String {
    text(&[seed; 32])
}

fn claim(home: &Home, token: &str, key: &Ed25519KeyPair) -> Claim {
    let mut claim = Claim {
        workspace_id: home.identities.instance().workspace_id.clone(),
        token: token.to_owned(),
        name: "Desktop “é”".to_owned(),
        public_key: text(key.public_key().as_ref()),
        signature: String::new(),
    };
    claim.signature = text(key.sign(claim.message().as_bytes()).as_ref());
    claim
}

#[track_caller]
fn reason<T: std::fmt::Debug>(given: Result<T, ReachError>) -> &'static str {
    match given {
        Err(ReachError::Refused { reason, .. }) => reason,
        other => panic!("not refused: {other:?}"),
    }
}

async fn registered(home: &Home, seed: u8, role: RegisteredClientRole) -> RegisteredClient {
    let given = Registration {
        name: "Phone".to_owned(),
        public_key: text(key(seed).public_key().as_ref()),
        role,
    };
    home.identities.register(&given).await.unwrap()
}

fn sign(challenge: &Challenge, seed: u8) -> String {
    text(key(seed).sign(challenge.message().as_bytes()).as_ref())
}

#[tokio::test]
async fn a_proof_is_good_once_for_its_device_and_for_half_a_minute() {
    let home = home().await;
    let one = registered(&home, 1, RegisteredClientRole::Socket).await;
    let other = registered(&home, 2, RegisteredClientRole::PairedDevice).await;
    let made = home.identities.challenge(&one.device_id).await.unwrap();
    // As it goes and comes back: what is beside it passed over.
    let mut sent = made.sent();
    sent["more"] = json!(1);
    assert_eq!(Challenge::read(&sent), Some(made.clone()));
    let identity = home.identities.authenticate(&made, &sign(&made, 1)).await;
    let identity = identity.unwrap();
    assert_eq!(identity.role, ClientRole::Socket);
    assert_eq!(identity.device_id, one.device_id);
    let failed = "AuthenticationFailed";
    let again = home.identities.authenticate(&made, &sign(&made, 1)).await;
    assert_eq!(reason(again), failed);

    // Spent by an attempt that fails: another's key, another device's name, another end.
    let made = home.identities.challenge(&one.device_id).await.unwrap();
    let by_another = home.identities.authenticate(&made, &sign(&made, 2)).await;
    assert_eq!(reason(by_another), failed);
    assert_eq!(
        reason(home.identities.authenticate(&made, &sign(&made, 1)).await),
        failed
    );
    let made = home.identities.challenge(&one.device_id).await.unwrap();
    for changed in [
        Challenge {
            device_id: other.device_id.clone(),
            ..made.clone()
        },
        Challenge {
            expires_at: made.expires_at + 1,
            ..made.clone()
        },
    ] {
        let made = home.identities.challenge(&one.device_id).await.unwrap();
        let changed = Challenge {
            nonce: made.nonce,
            ..changed
        };
        assert_eq!(
            reason(
                home.identities
                    .authenticate(&changed, &sign(&changed, 1))
                    .await
            ),
            failed
        );
    }
    let late = home.clock.clone();
    late.advance(Duration::from_secs(30)).await;
    assert_eq!(
        reason(home.identities.authenticate(&made, &sign(&made, 1)).await),
        failed
    );
}

#[tokio::test]
async fn a_device_is_asked_a_few_challenges_at_once_and_a_revoked_one_none() {
    let home = home().await;
    let one = registered(&home, 1, RegisteredClientRole::Socket).await;
    let mut made = Vec::new();
    for _ in 0..8 {
        made.push(home.identities.challenge(&one.device_id).await.unwrap());
    }
    let failed = "AuthenticationFailed";
    assert_eq!(
        reason(home.identities.challenge(&one.device_id).await),
        failed
    );
    // Another's bound is its own.
    let other = registered(&home, 2, RegisteredClientRole::Socket).await;
    home.identities.challenge(&other.device_id).await.unwrap();
    let unknown = format!("dev_{}", "0".repeat(32));
    assert_eq!(reason(home.identities.challenge(&unknown).await), failed);

    let identity = home
        .identities
        .authenticate(&made[0], &sign(&made[0], 1))
        .await;
    let identity = identity.unwrap();
    home.identities.check(&identity).await.unwrap();
    let watching = home.identities.watch(&one.device_id);
    home.identities.revoke(&one.device_id).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), watching.revoked())
        .await
        .unwrap();
    assert_eq!(
        reason(home.identities.check(&identity).await),
        "ClientRevoked"
    );
    assert_eq!(
        reason(
            home.identities
                .authenticate(&made[1], &sign(&made[1], 1))
                .await
        ),
        failed
    );
    assert_eq!(
        reason(home.identities.challenge(&one.device_id).await),
        failed
    );
}

#[tokio::test]
async fn takes_so_many_devices_and_a_key_for_one_alone() {
    let home = home().await;
    for seed in 0..100 {
        registered(&home, seed, RegisteredClientRole::Socket).await;
    }
    let more = Registration {
        name: "One more".to_owned(),
        public_key: text(key(200).public_key().as_ref()),
        role: RegisteredClientRole::Socket,
    };
    assert_eq!(reason(home.identities.register(&more).await), "ClientLimit");
    let first = registered(&home, 0, RegisteredClientRole::Socket).await;
    home.identities.revoke(&first.device_id).await.unwrap();
    home.identities.register(&more).await.unwrap();
    let again = Registration {
        public_key: first.public_key,
        ..more
    };
    assert_eq!(
        reason(home.identities.register(&again).await),
        "ClientAlreadyRegistered"
    );
}

#[tokio::test]
async fn competing_claims_pair_one_device() {
    let home = home().await;
    home.pairings.issue(&hash(&token(1))).unwrap();
    let (one, other) = (
        claim(&home, &token(1), &key(1)),
        claim(&home, &token(1), &key(2)),
    );
    let (one, other) = tokio::join!(home.pairings.complete(one), home.pairings.complete(other));
    assert_eq!(usize::from(one.is_ok()) + usize::from(other.is_ok()), 1);
}

#[tokio::test]
async fn a_claim_that_will_not_do_spends_nothing_and_a_code_runs_out() {
    let home = home().await;
    home.pairings.issue(&hash(&token(1))).unwrap();
    let good = claim(&home, &token(1), &key(1));
    for bad in [
        Claim {
            workspace_id: format!("home_{}", "0".repeat(32)),
            ..good.clone()
        },
        Claim {
            name: "Another device".to_owned(),
            ..good.clone()
        },
        Claim {
            public_key: text(key(2).public_key().as_ref()),
            ..good.clone()
        },
        Claim {
            token: token(2),
            ..good.clone()
        },
    ] {
        assert_eq!(reason(home.pairings.complete(bad).await), "PairingRefused");
    }
    let clock = home.clock.clone();
    clock.advance(4 * MINUTE).await;
    let device = home.pairings.complete(good.clone()).await.unwrap();
    // The same key asks again where its answer was lost.
    let again = home.pairings.complete(good.clone()).await.unwrap();
    assert_eq!(again.device_id, device.device_id);
    clock.advance(MINUTE).await;
    assert_eq!(reason(home.pairings.complete(good).await), "PairingRefused");
}

#[test]
fn reads_a_claim_one_way() {
    let sent = json!({
        "homeId": format!("home_{}", "a".repeat(32)),
        "token": token(1),
        "name": "Phone",
        "publicKey": text(&[7; 32]),
        "signature": text(&[7; 64]),
    });
    assert!(Claim::read(&sent).is_some());
    let mut key_another_way = text(&[7; 32]);
    key_another_way.replace_range(42.., "d");
    for (name, value) in [
        ("homeId", json!("home_1")),
        ("token", json!(format!("{}=", token(1)))),
        ("name", json!(" Phone")),
        ("name", json!("")),
        ("name", json!("a\u{7f}")),
        ("name", json!("é".repeat(121))),
        ("publicKey", json!(key_another_way)),
        ("signature", json!(text(&[7; 63]))),
        ("signature", Value::Null),
    ] {
        let mut changed = sent.clone();
        changed[name] = value.clone();
        assert!(Claim::read(&changed).is_none(), "{name}: {value}");
    }
}

#[tokio::test]
async fn so_many_codes_wait_at_once() {
    let home = home().await;
    for seed in 0..32 {
        home.pairings.issue(&hash(&token(seed))).unwrap();
    }
    assert_eq!(
        reason(home.pairings.issue(&hash(&token(40)))),
        "PairingLimit"
    );
    home.pairings.issue(&hash(&token(0))).unwrap();
    assert_eq!(reason(home.pairings.issue("a hash")), "PairingRefused");
    let clock = home.clock.clone();
    clock.advance(5 * MINUTE).await;
    home.pairings.issue(&hash(&token(40))).unwrap();
}

fn reach() -> PhoneReach {
    let made = self_signed("Althar", &["mac.local".to_owned()], NOW, None).unwrap();
    let served = Served {
        certificate: made.certificate.into_bytes(),
        key: made.key.into_bytes(),
        authority: None,
    };
    PhoneReach {
        origin: "https://mac.local:6769".to_owned(),
        trust: served.trust().unwrap(),
    }
}

#[tokio::test]
async fn says_which_device_a_code_paired_a_while_after_it_ran_out() {
    let home = home().await;
    assert_eq!(reason(home.pairings.create()), "PhonesCantReach");
    home.pairings.reachable(Some(reach()));
    let made = home.pairings.create().unwrap();
    let body = made.code.strip_prefix("althar-pairing1.").unwrap();
    assert_eq!(made.link, format!("https://althar.ai/pair#1.{body}"));
    let body: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(body).unwrap()).unwrap();
    let bearer = body["token"].as_str().unwrap();
    assert_eq!(hash(bearer), made.token_hash);
    let clock = home.clock.clone();
    clock.advance(4 * MINUTE).await;
    let device = home
        .pairings
        .complete(claim(&home, bearer, &key(1)))
        .await
        .unwrap();
    clock.advance(2 * MINUTE).await;
    // Another code clears those run out away.
    let unused = home.pairings.create().unwrap();
    let paired = home.pairings.status(&made.token_hash).await.unwrap();
    assert!(
        matches!(paired, PairingStatus::Paired(paired) if paired.device.device_id == device.device_id)
    );
    let waiting = home.pairings.status(&unused.token_hash).await.unwrap();
    assert!(matches!(waiting, PairingStatus::Waiting(_)));
    clock.advance(15 * MINUTE).await;
    for hash in [&made.token_hash, &unused.token_hash] {
        let status = home.pairings.status(hash).await.unwrap();
        assert!(matches!(status, PairingStatus::Expired(_)), "{status:?}");
    }
}

#[tokio::test]
async fn phones_shut_out_leave_no_code_good() {
    let home = home().await;
    assert_eq!(reason(home.pairings.set_access(true).await), "Forbidden");
    let (own, reach) = (home.pairings.clone(), reach());
    let switch = move |on: bool| {
        own.reachable(on.then(|| reach.clone()));
        let done: futures_util::future::BoxFuture<'static, _> = Box::pin(async { Ok(()) });
        done
    };
    home.pairings.switchable(Arc::new(switch), false);
    let access = home.pairings.set_access(true).await.unwrap();
    assert!(access.on && access.switchable && access.origin.is_some());
    let made = home.pairings.create().unwrap();
    let access = home.pairings.set_access(false).await.unwrap();
    assert!(!access.on && access.origin.is_none());
    let status = home.pairings.status(&made.token_hash).await.unwrap();
    assert!(matches!(status, PairingStatus::Expired(_)));
    assert_eq!(reason(home.pairings.create()), "PhonesCantReach");
}

#[tokio::test]
async fn only_a_connections_leave_is_taken_as_ones() {
    let home = home().await;
    let window = registered(&home, 1, RegisteredClientRole::PairedDevice).await;
    let refused = home.pairings.revoke_connection(&window.device_id).await;
    assert_eq!(reason(refused), "ClientNotFound");
    let still = home.identities.lookup(&window.device_id).await.unwrap();
    assert!(still.unwrap().revoked_at.is_none());
}

#[test]
fn a_certificate_and_key_made_by_the_typescript_are_served_again() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../packages/transport-node/tests/fixtures/tls");
    let read = |name: &str| std::fs::read(fixtures.join(name)).unwrap();
    let kept = String::from_utf8(read("key.pem")).unwrap();
    let pin = |certificate: Vec<u8>| {
        let served = Served {
            certificate,
            key: kept.clone().into_bytes(),
            authority: None,
        };
        served.trust().unwrap().key_pin
    };
    let its = pin(read("certificate.pem"));
    let hosts = ["mac.local".to_owned()];
    let again = self_signed("Althar", &hosts, NOW, Some(&kept)).unwrap();
    assert_eq!(pin(again.certificate.into_bytes()), its);
    assert_eq!(pin(read("renewed-certificate.pem")), its);
    assert_ne!(pin(read("other-certificate.pem")), its);
}
