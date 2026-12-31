//! A workspace the tests ask, and nothing else of the runtime.

// Each test file takes what it needs of it.
#![allow(dead_code)]

use std::sync::Arc;

use althar_domain::{MovePolicy, SeededRandom};
use althar_kit::clock::SteppedClock;
use althar_record::{Ledger, Making, Options, Store, set};
use althar_rt_reach::identities::ClientIdentities;
use althar_rt_reach::pairings::DevicePairings;
use althar_rt_store::{Instance, Reads};

/// Where its clock stands first.
pub const NOW: i64 = 1_796_115_600_000;
const AT: &str = "2026-12-01T09:00:00.000Z";

/// A workspace whose devices and pairing codes are asked, on a store of its own.
pub struct Home {
    pub clock: SteppedClock,
    pub identities: ClientIdentities,
    pub pairings: DevicePairings,
    pub ledger: Ledger,
    pub reads: Reads,
    _folder: tempfile::TempDir,
}

/// One of this id.
pub async fn home_of(workspace_id: &str) -> Home {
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
        workspace_id: workspace_id.to_owned(),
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
    let reads = Reads::new(store);
    let identities = ClientIdentities::new(ledger.clone(), reads.clone(), instance, clock.shared());
    let pairings = DevicePairings::new(identities.clone(), clock.shared(), None);
    Home {
        clock,
        identities,
        pairings,
        ledger,
        reads,
        _folder: folder,
    }
}
