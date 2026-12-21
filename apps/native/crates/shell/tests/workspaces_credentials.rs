//! The connection credentials, as `apps/desktop/tests/main/workspaces/pairWorkspaces.test.ts` tests them ('connection
//! credentials' and 'the key this window offers a workspace as its owner'), with a sealing of the test's own in the
//! keyring's place. Calls are made one after another, as the shell makes them, so the TS's concurrent retries are
//! successive here, and Undo, a closure called once, is not called twice.

#![cfg(unix)]

use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::rc::Rc;

use althar_client::elsewhere::ports::{Keys, PendingKey};
use althar_contract::transport::device::verify;
use althar_shell::workspaces::credentials::{ConnectionKeys, Protect};
use futures_lite::future::block_on;
use serde_json::Value;

const WORKSPACE: &str = "home_11111111111111111111111111111111";
const OTHER: &str = "home_99999999999999999999999999999999";
const DEVICE: &str = "dev_22222222222222222222222222222222";

/// A sealing that makes the sealed unlike the plain, and says what it sealed so a test can look for it on the disk.
#[derive(Default)]
struct Fake {
    sealed: RefCell<Vec<String>>,
    refuses: Cell<bool>,
}

impl Protect for Fake {
    fn seal(&self, plain: &str) -> Result<Vec<u8>, String> {
        if self.refuses.get() {
            return Err("Unlock the keyring.".to_owned());
        }
        self.sealed.borrow_mut().push(plain.to_owned());
        Ok(plain.bytes().rev().map(|byte| byte ^ 0x5a).collect())
    }
    fn open(&self, sealed: &[u8]) -> Result<String, String> {
        if self.refuses.get() {
            return Err("Unlock the keyring.".to_owned());
        }
        String::from_utf8(sealed.iter().rev().map(|byte| byte ^ 0x5a).collect())
            .map_err(|_| "Unlock the keyring.".to_owned())
    }
    fn available(&self) -> bool {
        !self.refuses.get()
    }
}

impl Fake {
    /// The private halves sealed so far.
    fn private_keys(&self) -> Vec<String> {
        self.sealed
            .borrow()
            .iter()
            .map(|plain| {
                let value: Value = serde_json::from_str(plain).unwrap();
                value["privateKey"].as_str().unwrap().to_owned()
            })
            .collect()
    }
}

fn keys(profile: &Path, fake: &Rc<Fake>) -> ConnectionKeys {
    ConnectionKeys::with_clock(profile, fake.clone(), Rc::new(|| 0))
}

fn read(profile: &Path, name: &str) -> String {
    fs::read_to_string(profile.join(format!("connection-keys/{name}.json"))).unwrap()
}

fn rewrite(profile: &Path, name: &str, value: &Value) {
    let path = profile.join(format!("connection-keys/{name}.json"));
    fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
}

fn pending(keys: &ConnectionKeys, hash: &str, expires: i64, used: &[&str]) -> PendingKey {
    let used = used.iter().map(|id| (*id).to_owned()).collect();
    block_on(keys.pending(hash, expires, used)).unwrap()
}

/// Whether the signer signs as the public key says.
fn signs_as(signer: &dyn althar_contract::transport::device::Sign, public_key: &str) -> bool {
    let signature = signer.sign("message").unwrap();
    verify(public_key, "message", &signature)
}

#[test]
fn removes_a_forgotten_key_from_disk_and_restores_only_its_original_sealed_record_through_undo() {
    let profile = tempfile::tempdir().unwrap();
    let fake = Rc::new(Fake::default());
    let store = keys(profile.path(), &fake);
    let hash = "5".repeat(64);
    let first = pending(&store, &hash, 100, &[]);
    let restore = block_on(store.forget(&first.id)).unwrap();
    assert!(!read(profile.path(), "devices").contains(&first.id));
    let error = block_on(keys(profile.path(), &fake).device(&first.id))
        .err()
        .unwrap();
    assert!(error.contains("safely"), "{error}");
    block_on(restore.expect("a restore")()).unwrap();
    let signer = block_on(store.device(&first.id)).unwrap();
    assert!(signs_as(signer.as_ref(), &first.public_key));
    for private in fake.private_keys() {
        assert!(!read(profile.path(), "devices").contains(&private));
    }
    let nothing = block_on(store.forget(&format!("remote_{}", "0".repeat(32)))).unwrap();
    assert!(nothing.is_none());
}

#[test]
fn does_not_overwrite_a_newer_pending_key_when_an_old_connection_is_restored() {
    let profile = tempfile::tempdir().unwrap();
    let fake = Rc::new(Fake::default());
    let store = keys(profile.path(), &fake);
    let hash = "5".repeat(64);
    let first = pending(&store, &hash, 100, &[]);
    let restore = block_on(store.forget(&first.id)).unwrap();
    let newer = pending(&store, &hash, 100, &[]);
    let error = block_on(restore.unwrap()()).unwrap_err();
    assert!(error.contains("safely"), "{error}");
    let signer = block_on(store.device(&newer.id)).unwrap();
    assert!(signs_as(signer.as_ref(), &newer.public_key));
}

#[test]
fn saves_only_sealed_keys_and_reuses_a_pending_key_across_retries_and_restarts() {
    let profile = tempfile::tempdir().unwrap();
    let fake = Rc::new(Fake::default());
    let store = keys(profile.path(), &fake);
    let hash = "5".repeat(64);
    let first = pending(&store, &hash, 100, &[]);
    let retry = pending(&store, &hash, 100, &[]);
    assert_eq!(retry.id, first.id);
    assert_eq!(retry.public_key, first.public_key);
    let signer = block_on(keys(profile.path(), &fake).device(&first.id)).unwrap();
    assert!(signs_as(signer.as_ref(), &first.public_key));
    let bytes = read(profile.path(), "devices");
    for private in fake.private_keys() {
        assert!(!bytes.contains(&private));
    }
    assert!(!bytes.contains("privateKey"));
    let mode = fs::metadata(profile.path().join("connection-keys/devices.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn fails_before_publishing_a_key_when_os_protection_is_unavailable() {
    let profile = tempfile::tempdir().unwrap();
    let fake = Rc::new(Fake::default());
    fake.refuses.set(true);
    let store = keys(profile.path(), &fake);
    let error = block_on(store.pending(&"5".repeat(64), 100, Vec::new()))
        .err()
        .unwrap();
    assert!(error.contains("Unlock the keyring"), "{error}");
    assert!(!profile.path().join("connection-keys/devices.json").exists());
}

#[test]
fn binds_sealed_data_to_the_record_and_retains_expired_keys_while_a_saved_workspace_references_them()
 {
    let profile = tempfile::tempdir().unwrap();
    let fake = Rc::new(Fake::default());
    let now = Rc::new(Cell::new(0));
    let clock = now.clone();
    let store =
        ConnectionKeys::with_clock(profile.path(), fake.clone(), Rc::new(move || clock.get()));
    let first = pending(&store, &"5".repeat(64), 10, &[]);
    now.set(20);
    pending(&store, &"6".repeat(64), 100, &[&first.id]);
    let signer = block_on(store.device(&first.id)).unwrap();
    assert!(signs_as(signer.as_ref(), &first.public_key));
    let mut file: Value = serde_json::from_str(&read(profile.path(), "devices")).unwrap();
    assert_eq!(file["version"], 1);
    file["keys"][0]["pairingHash"] = Value::String("7".repeat(64));
    rewrite(profile.path(), "devices", &file);
    let error = block_on(store.device(&first.id)).err().unwrap();
    assert!(error.contains("safely"), "{error}");
}

#[test]
fn is_one_for_each_workspace_made_once_and_sealed_and_signs_in_only_once_the_workspace_took_it() {
    let profile = tempfile::tempdir().unwrap();
    let fake = Rc::new(Fake::default());
    let store = keys(profile.path(), &fake);
    let first = store.owner_key(WORKSPACE).unwrap();
    assert_eq!(store.owner_key(WORKSPACE).unwrap(), first);
    assert_ne!(store.owner_key(OTHER).unwrap().public_key, first.public_key);
    // Offered, not taken: no way in as the owner yet.
    assert!(block_on(store.owner(WORKSPACE)).is_none());
    store
        .owner_taken(WORKSPACE, &first.public_key, DEVICE)
        .unwrap();
    let owner = block_on(keys(profile.path(), &fake).owner(WORKSPACE)).expect("an owner");
    assert_eq!(owner.device_id, DEVICE);
    assert!(signs_as(owner.signer.as_ref(), &first.public_key));
    let again = store.owner_key(WORKSPACE).unwrap();
    assert_eq!(again.public_key, first.public_key);
    assert_eq!(again.device_id.as_deref(), Some(DEVICE));
    let bytes = read(profile.path(), "owners");
    for private in fake.private_keys() {
        assert!(!bytes.contains(&private));
    }
    assert!(!bytes.contains("privateKey"));
    // A release from before owners reads its devices as ever: owners are a file of their own.
    assert!(!profile.path().join("connection-keys/devices.json").exists());
}

#[test]
fn is_taken_only_as_the_key_it_offered_that_workspace_and_never_as_anothers() {
    let profile = tempfile::tempdir().unwrap();
    let fake = Rc::new(Fake::default());
    let store = keys(profile.path(), &fake);
    let first = store.owner_key(WORKSPACE).unwrap();
    let second = store.owner_key(OTHER).unwrap();
    let wrong = store
        .owner_taken(WORKSPACE, &second.public_key, DEVICE)
        .unwrap_err();
    assert!(wrong.contains("safely"), "{wrong}");
    let wrong = store
        .owner_taken(OTHER, &first.public_key, DEVICE)
        .unwrap_err();
    assert!(wrong.contains("safely"), "{wrong}");
    assert!(
        store
            .owner_taken(WORKSPACE, &first.public_key, "dev_not-one")
            .is_err()
    );
    assert!(block_on(store.owner(WORKSPACE)).is_none());
    // Sealed data moved to another workspace's record doesn't open there.
    store
        .owner_taken(WORKSPACE, &first.public_key, DEVICE)
        .unwrap();
    store
        .owner_taken(OTHER, &second.public_key, DEVICE)
        .unwrap();
    let mut file: Value = serde_json::from_str(&read(profile.path(), "owners")).unwrap();
    let sealed = file["owners"][1]["sealed"].clone();
    file["owners"][0]["sealed"] = sealed;
    rewrite(profile.path(), "owners", &file);
    let error = store.signing_owner(WORKSPACE).unwrap_err();
    assert!(error.contains("safely"), "{error}");
}

#[test]
fn makes_none_where_os_protection_is_unavailable() {
    let profile = tempfile::tempdir().unwrap();
    let fake = Rc::new(Fake::default());
    fake.refuses.set(true);
    let store = keys(profile.path(), &fake);
    let error = store.owner_key(WORKSPACE).unwrap_err();
    assert!(error.contains("Unlock the keyring"), "{error}");
    assert!(!profile.path().join("connection-keys/owners.json").exists());
}
