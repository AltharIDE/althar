//! The window made its workspace's owner, as `apps/desktop/tests/main/workspaces/workspaceOwner.test.ts` tests it, with a
//! sealing of the test's own in the keyring's place and a fake ssh.

#![cfg(unix)]

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::transport::ssh::SshTarget;
use althar_shell::workspaces::credentials::{ConnectionKeys, OwnerOffer, Protect};
use althar_shell::workspaces::owner::{OwnerKeys, WorkspaceOwners};
use althar_shell::workspaces::run::{Cancel, Ran, RunOptions};

const WORKSPACE: &str = "home_11111111111111111111111111111111";
const OTHER: &str = "home_99999999999999999999999999999999";
const DEVICE: &str = "dev_22222222222222222222222222222222";

/// A sealing that makes the sealed unlike the plain.
struct Fake;

impl Protect for Fake {
    fn seal(&self, plain: &str) -> Result<Vec<u8>, String> {
        Ok(plain.bytes().rev().map(|byte| byte ^ 0x5a).collect())
    }
    fn open(&self, sealed: &[u8]) -> Result<String, String> {
        String::from_utf8(sealed.iter().rev().map(|byte| byte ^ 0x5a).collect())
            .map_err(|_| "Unlock the keyring.".to_owned())
    }
    fn available(&self) -> bool {
        true
    }
}

fn target() -> SshTarget {
    SshTarget {
        target: "deploy@vps.test".to_owned(),
        port: Some(2222),
        ..SshTarget::default()
    }
}

fn ran(code: Option<i32>, stdout: &str, stderr: &str) -> Ran {
    Ran {
        code,
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
        timed_out: false,
    }
}

fn claimed(enrolled: bool, home_id: &str) -> Ran {
    ran(
        Some(0),
        &format!(
            "{}\n",
            serde_json::json!({ "homeId": home_id, "deviceId": DEVICE, "enrolled": enrolled })
        ),
        "",
    )
}

/// A workspace, by what its `claim-owner` answers, with the window's own key store and log.
struct At {
    _root: tempfile::TempDir,
    keys: ConnectionKeys,
    logged: RefCell<Vec<String>>,
    calls: RefCell<Vec<Vec<String>>>,
    answer: Box<dyn Fn() -> Ran>,
}

fn workspace(answer: impl Fn() -> Ran + 'static) -> At {
    let root = tempfile::tempdir().unwrap();
    let keys = ConnectionKeys::new(root.path(), Rc::new(Fake));
    At {
        _root: root,
        keys,
        logged: RefCell::default(),
        calls: RefCell::default(),
        answer: Box::new(answer),
    }
}

impl At {
    fn claim_with(&self, credentials: &dyn OwnerKeys) -> bool {
        let run = |args: &[String], _options: RunOptions<'_>| {
            self.calls.borrow_mut().push(args.to_vec());
            (self.answer)()
        };
        let log = |line: &str| self.logged.borrow_mut().push(line.to_owned());
        WorkspaceOwners {
            credentials,
            run: &run,
            name: "studio".to_owned(),
            log: &log,
        }
        .claim(&target(), WORKSPACE, &Cancel::new())
    }

    fn claim(&self) -> bool {
        self.claim_with(&self.keys)
    }

    fn owner_device(&self, id: &str) -> Option<String> {
        self.keys
            .signing_owner(id)
            .unwrap()
            .map(|(device, _)| device)
    }
}

#[test]
fn offers_the_workspace_a_key_of_its_own_by_the_ssh_its_given_and_signs_in_with_it_once_the_workspace_took_it()
 {
    let at = workspace(|| claimed(true, WORKSPACE));
    assert!(at.claim());
    let public_key = at.keys.owner_key(WORKSPACE).unwrap().public_key;
    let calls = at.calls.borrow().clone();
    let remote = calls[0].last().unwrap();
    assert!(remote.contains("claim-owner --owner-key"));
    assert!(remote.contains(&public_key));
    assert!(remote.contains("studio"));
    assert!(remote.contains("--json"));
    for expected in [
        "-oStrictHostKeyChecking=yes",
        "-p",
        "2222",
        "deploy@vps.test",
    ] {
        assert!(calls[0].iter().any(|arg| arg == expected), "{expected}");
    }
    assert_eq!(at.owner_device(WORKSPACE).as_deref(), Some(DEVICE));
    // Claimed again, as each update does: the same key, the owner already.
    assert!(at.claim());
    assert!(at.calls.borrow()[1].last().unwrap().contains(&public_key));
}

/// A keyring that can't be opened.
struct Locked;

impl OwnerKeys for Locked {
    fn owner_key(&self, _: &str) -> Result<OwnerOffer, String> {
        Err("Unlock the keyring.".to_owned())
    }
    fn owner_taken(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

#[test]
fn stays_the_ssh_accounts_socket_where_the_workspace_refuses_it_and_never_throws() {
    let refusals = [
        // Another window's key is its owner's.
        ran(
            Some(1),
            "",
            "This workspace has an owner already: another window’s key. It stays this window’s socket.\n",
        ),
        // A release from before owners.
        ran(
            Some(2),
            "",
            "Unknown host command or option. Run althar-host --help.\n",
        ),
        ran(
            Some(255),
            "",
            "ssh: connect to host vps.test port 2222: Connection refused\n",
        ),
        ran(None, "", ""),
        // Done, yet saying nothing the window reads.
        ran(Some(0), "claimed\n", ""),
    ];
    for refusal in refusals {
        let at = workspace(move || refusal.clone());
        assert!(!at.claim());
        assert_eq!(at.owner_device(WORKSPACE), None);
        assert_eq!(at.logged.borrow().len(), 1);
    }
    // Its keys can't be opened: nothing is offered.
    let locked = workspace(|| claimed(true, WORKSPACE));
    assert!(!locked.claim_with(&Locked));
    assert!(locked.calls.borrow().is_empty());
    assert!(
        locked
            .logged
            .borrow()
            .join("\n")
            .contains("Unlock the keyring")
    );
}

#[test]
fn takes_no_device_of_another_workspace_than_the_one_it_means() {
    let at = workspace(|| claimed(true, OTHER));
    assert!(!at.claim());
    assert_eq!(at.owner_device(WORKSPACE), None);
    assert_eq!(at.owner_device(OTHER), None);
}
