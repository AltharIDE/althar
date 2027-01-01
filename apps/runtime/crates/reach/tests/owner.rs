//! The person's window enrolled as a workspace's owner, as its host does while the workspace's service is stopped
//! (packages/runtime/tests/api/clients/ownerEnrollment.test.ts): once, by one key, and never while anything else has the
//! store open.

#[path = "support/home.rs"]
mod support;

use std::path::Path;

use althar_kit::clock::SteppedClock;
use althar_record::{Ledger, Making, OpenError, Options, Store};
use althar_rt_reach::identities::Registration;
use althar_rt_reach::owner::{EnrollError, Enrolled, OwnerRefusedWhy, enroll, enroll_stopped};
use althar_rt_store::Launch;
use althar_wire::generated::{ClientRole, RegisteredClientRole};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::signature::{Ed25519KeyPair, KeyPair};
use support::{NOW, home_of};

fn key(seed: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
}

fn public(seed: u8) -> String {
    URL_SAFE_NO_PAD.encode(key(seed).public_key().as_ref())
}

#[track_caller]
fn why(given: Result<Enrolled, EnrollError>) -> OwnerRefusedWhy {
    match given {
        Err(EnrollError::Refused(why)) => why,
        other => panic!("not refused: {other:?}"),
    }
}

fn store(profile: &Path) -> Options {
    Options::file(profile.join("althar.sqlite")).backups(profile.join("backups"))
}

async fn stopped(profile: &Path, name: &str, seed: u8) -> Result<Enrolled, EnrollError> {
    let clock = SteppedClock::at(NOW).shared();
    enroll_stopped(store(profile), clock, name, &public(seed)).await
}

/// A ledger on the profile's store, as its service has it while it runs.
fn running(profile: &Path) -> Ledger {
    let making = Making::new(
        std::sync::Arc::new(|| NOW),
        althar_domain::MovePolicy::refusing(),
    );
    Ledger::new(Store::open(store(profile)).unwrap(), making, || {})
}

#[tokio::test]
async fn one_key_is_the_owner_and_no_other_while_it_is() {
    let home = home_of(&format!("home_{:032}", 1)).await;
    let person = home.identities.instance().clone();
    let of = person.clone();
    let made = home.ledger.write(None, move |writing| {
        writing.insert(&althar_record::set!("runtime_workspaces";
            "singleton" => 1,
            "id" => of.workspace_id.clone(),
            "device_id" => of.device_id.clone(),
            "person_id" => of.person_id.clone(),
            "created_at" => "2026-12-01T09:00:00.000Z".to_owned(),
        ))
    });
    made.await.unwrap();

    let first = enroll(&home.ledger, " Studio Mac ", &public(1))
        .await
        .unwrap();
    assert!(first.enrolled);
    assert_eq!(first.workspace_id, person.workspace_id);
    let again = enroll(&home.ledger, "Studio Mac", &public(1)).await;
    assert_eq!(
        again.unwrap(),
        Enrolled {
            enrolled: false,
            ..first.clone()
        }
    );
    let device = home
        .identities
        .lookup(&first.device_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (device.name.as_str(), &device.role, device.revision),
        ("Studio Mac", &RegisteredClientRole::PairedDevice, 1)
    );
    // It comes in as the person, by the key it was enrolled with and no other.
    for (seed, comes_in) in [(1, true), (2, false)] {
        let challenge = home.identities.challenge(&first.device_id).await.unwrap();
        let signed = key(seed).sign(challenge.message().as_bytes());
        let signed = URL_SAFE_NO_PAD.encode(signed.as_ref());
        let came = home.identities.authenticate(&challenge, &signed).await;
        assert_eq!(came.is_ok(), comes_in);
        if let Ok(identity) = came {
            assert_eq!(identity.role, ClientRole::PairedDevice);
            assert_eq!(identity.actor_id, person.person_id);
        }
    }

    // Another window, or anything else asking with a key of its own, is refused while the workspace has an owner.
    let other = enroll(&home.ledger, "Laptop", &public(2)).await;
    assert_eq!(why(other), OwnerRefusedWhy::Owned);
    // A key a socket was paired with is that socket's: it is never made the person.
    let phone = Registration {
        name: "Phone".to_owned(),
        public_key: public(3),
        role: RegisteredClientRole::Socket,
    };
    home.identities.register(&phone).await.unwrap();
    let phone = enroll(&home.ledger, "Phone", &public(3)).await;
    assert_eq!(why(phone), OwnerRefusedWhy::KeyTaken);
    let bad = enroll(&home.ledger, "Bad", "bad").await;
    assert_eq!(why(bad), OwnerRefusedWhy::BadKey);
    let unnamed = enroll(&home.ledger, "  ", &public(4)).await;
    assert_eq!(why(unnamed), OwnerRefusedWhy::BadKey);
    // Revoked, its key stays revoked; the workspace may take a new owner.
    home.identities.revoke(&first.device_id).await.unwrap();
    let revoked = enroll(&home.ledger, "Studio Mac", &public(1)).await;
    assert_eq!(why(revoked), OwnerRefusedWhy::KeyTaken);
    let next = enroll(&home.ledger, "Laptop", &public(2)).await;
    assert!(next.unwrap().enrolled);
}

#[tokio::test]
async fn is_enrolled_only_while_nothing_else_has_the_store_open() {
    let folder = tempfile::tempdir().unwrap();
    let profile = folder.path();
    // A store with no workspace yet has nobody to be the owner of.
    assert_eq!(
        why(stopped(profile, "Studio Mac", 1).await),
        OwnerRefusedWhy::Unset
    );
    let service = running(profile);
    Launch::begin(&service, "test", "Host").await.unwrap();
    let held = stopped(profile, "Studio Mac", 1).await;
    assert!(
        matches!(
            held,
            Err(EnrollError::Open(OpenError::DatabaseInUse { .. }))
        ),
        "{held:?}"
    );
    drop(service);
    assert!(stopped(profile, "Studio Mac", 1).await.unwrap().enrolled);
    assert_eq!(
        why(stopped(profile, "Laptop", 2).await),
        OwnerRefusedWhy::Owned
    );
    // And its service has it back at once.
    drop(running(profile));
}
