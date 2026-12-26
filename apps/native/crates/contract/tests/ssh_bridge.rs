//! A workspace reached over OpenSSH's stdio (`@althar/transport-node`'s `ssh/bridgeProtocol.ts`): the bridge's first frame
//! says who the workspace took the connection for, the workspace's ready follows, and a refusal is said as the client's
//! error, for another API version which of the two to update. OpenSSH is a stand-in here, which plays the bridge.

#![cfg(unix)]

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use althar_contract::transport::device::{ClientChallenge, DeviceKey, verify};
use althar_contract::transport::ssh::{self, SshTarget};
use althar_contract::transport::wsl::{self, WslTarget};
use althar_contract::{API_VERSION, ClientRole};
use futures_lite::future::block_on;

/// Held through each test: a script written while another test forks can't be run (`ETXTBSY`), as the child holds it
/// open for writing until it execs.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

const HOME: &str = "home_11111111111111111111111111111111";

/// What the stand-in does, in order: writes a frame (its JSON, as the wire has it), or reads one, kept in `read`.
enum Step {
    Write(String),
    Read,
}

/// An `ssh` that writes the frames given, each its JSON as the wire has it, then waits for its input to close.
fn bridge(frames: &[String]) -> (tempfile::TempDir, PathBuf) {
    playing(&frames.iter().cloned().map(Step::Write).collect::<Vec<_>>())
}

/// An `ssh` that plays the steps given, keeping what it reads in `read` in its folder, its arguments in `arguments`, then
/// waits for its input to close.
fn playing(steps: &[Step]) -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("ssh");
    let steps = steps
        .iter()
        .map(|step| match step {
            Step::Write(frame) => {
                let value: serde_json::Value = serde_json::from_str(frame).unwrap();
                let body = althar_contract::wire::encode_json(&value).unwrap();
                let hex: String = body.iter().map(|byte| format!("{byte:02x}")).collect();
                format!("'{hex}'")
            }
            Step::Read => "None".to_owned(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let read = folder.path().join("read");
    let arguments = folder.path().join("arguments");
    std::fs::write(
        &program,
        format!(
            "#!/usr/bin/env python3\nimport sys, struct\nopen({arguments:?}, 'w').write(' '.join(sys.argv[1:]))\nkept = open({read:?}, 'w')\nfor step in [{steps}]:\n    if step is None:\n        size = struct.unpack('>I', sys.stdin.buffer.read(4))[0]\n        kept.write(sys.stdin.buffer.read(size).hex() + '\\n'); kept.flush()\n    else:\n        body = bytes.fromhex(step)\n        sys.stdout.buffer.write(struct.pack('>I', len(body)) + body); sys.stdout.flush()\nsys.stdin.buffer.read()\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    (folder, program)
}

/// What the stand-in read, each frame's JSON.
fn read(folder: &tempfile::TempDir) -> Vec<serde_json::Value> {
    std::fs::read_to_string(folder.path().join("read"))
        .unwrap_or_default()
        .lines()
        .map(|hex| {
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
                .collect();
            althar_contract::wire::decode_json(&bytes).unwrap()
        })
        .collect()
}

fn target() -> SshTarget {
    SshTarget {
        target: "fixture".into(),
        ..Default::default()
    }
}

fn authenticated(workspace: &str, role: &str) -> String {
    authenticated_as(workspace, &format!("dev_{}", "2".repeat(32)), role)
}

fn authenticated_as(workspace: &str, device: &str, role: &str) -> String {
    format!(
        r#"{{"type":"Authenticated","identity":{{"workspaceId":"{workspace}","actorId":"act_{a}","deviceId":"{device}","role":"{role}"}},"apiVersion":{API_VERSION}}}"#,
        a = "3".repeat(32),
    )
}

const OWNER: &str = "dev_77777777777777777777777777777777";

fn challenge() -> String {
    format!(
        r#"{{"protocol":1,"homeId":"{HOME}","deviceId":"{OWNER}","apiVersion":{API_VERSION},"nonce":"{nonce}","expiresAt":1900000000000}}"#,
        nonce = "n".repeat(43)
    )
}

#[test]
fn signs_in_through_the_bridge_as_the_owner_answering_the_workspaces_challenge_with_its_key() {
    let _one = one_at_a_time();
    let key = DeviceKey::create().unwrap();
    let (folder, program) = playing(&[
        Step::Write(r#"{"type":"BridgeOpened","protocol":1}"#.into()),
        Step::Read,
        Step::Write(challenge()),
        Step::Read,
        Step::Write(authenticated_as(HOME, OWNER, "paired_device")),
        Step::Write("[0]".into()),
    ]);
    let bridged = block_on(ssh::connect(
        &program,
        &HashMap::new(),
        &target(),
        HOME,
        Some((OWNER, &key)),
    ))
    .unwrap();
    assert_eq!(bridged.identity.role, ClientRole::PairedDevice);
    assert_eq!(bridged.identity.device_id, OWNER);
    let arguments = std::fs::read_to_string(folder.path().join("arguments")).unwrap();
    assert!(
        arguments.contains("--device-id") && arguments.contains(OWNER),
        "{arguments}"
    );
    let said = read(&folder);
    assert_eq!(said[0]["type"], "Hello");
    assert_eq!(
        said[0]["auth"],
        serde_json::json!({ "kind": "device", "deviceId": OWNER })
    );
    assert_eq!(said[1]["type"], "Proof");
    let answered = ClientChallenge::read(said[1]["challenge"].clone()).unwrap();
    let signature = said[1]["signature"].as_str().unwrap();
    assert!(verify(&key.public_key, &answered.message(), signature));
}

#[test]
fn goes_on_as_the_ssh_accounts_socket_where_the_workspace_doesnt_take_the_owner() {
    let _one = one_at_a_time();
    let key = DeviceKey::create().unwrap();
    // A release from before owners answers as its socket; the owner's way in is refused, and the socket's taken.
    let (folder, program) = playing(&[
        Step::Write(authenticated(HOME, "socket")),
        Step::Write("[0]".into()),
    ]);
    let refused = block_on(ssh::open_as_owner(
        &program,
        &HashMap::new(),
        &target(),
        HOME,
        OWNER,
        &key,
    ))
    .err()
    .expect("refused as the owner");
    assert_eq!(refused.reason, "AuthenticationFailed");
    drop(folder);
    let (_folder, program) = playing(&[
        Step::Write(authenticated(HOME, "socket")),
        Step::Write("[0]".into()),
    ]);
    let bridged = block_on(ssh::connect(
        &program,
        &HashMap::new(),
        &target(),
        HOME,
        Some((OWNER, &key)),
    ))
    .unwrap();
    assert_eq!(bridged.identity.role, ClientRole::Socket);
}

#[test]
fn takes_the_workspaces_socket_as_the_bridge_says_it_and_its_ready() {
    let _one = one_at_a_time();
    let (_folder, program) = bridge(&[authenticated(HOME, "socket"), "[0]".into()]);
    let bridged = block_on(ssh::open(&program, &HashMap::new(), &target(), HOME)).unwrap();
    assert_eq!(bridged.identity.workspace_id, HOME);
    assert_eq!(bridged.identity.role, ClientRole::Socket);
}

#[test]
fn refuses_another_workspace_or_another_authority() {
    let _one = one_at_a_time();
    let other = "home_99999999999999999999999999999999";
    let (_folder, program) = bridge(&[authenticated(other, "socket"), "[0]".into()]);
    let refused = block_on(ssh::open(&program, &HashMap::new(), &target(), HOME))
        .err()
        .expect("refused");
    assert_eq!(refused.reason, "HomeMismatch");
    {
        let frames = vec![authenticated(HOME, "window"), "[0]".into()];
        let (_folder, program) = bridge(&frames);
        let refused = block_on(ssh::open(&program, &HashMap::new(), &target(), HOME))
            .err()
            .expect("refused");
        assert_eq!(
            refused.reason, "AuthenticationFailed",
            "{frames:?}: {refused:?}"
        );
    }
}

#[test]
fn says_a_refusal_as_the_bridge_gives_it_and_which_to_update_for_another_version() {
    let _one = one_at_a_time();
    let (_folder, program) = bridge(&[format!(
        r#"{{"type":"BridgeRejected","protocol":1,"reason":"ApiVersionMismatch","apiVersion":{}}}"#,
        API_VERSION + 1
    )]);
    let refused = block_on(ssh::open(&program, &HashMap::new(), &target(), HOME))
        .err()
        .expect("refused");
    assert_eq!(refused.reason, "ApiVersionMismatch");
    let (_folder, program) =
        bridge(&[r#"{"type":"BridgeRejected","protocol":1,"reason":"HostUnavailable"}"#.into()]);
    let refused = block_on(ssh::open(&program, &HashMap::new(), &target(), HOME))
        .err()
        .expect("refused");
    assert_eq!(refused.reason, "HostUnavailable");
}

#[test]
fn says_the_host_didnt_become_ready_where_openssh_ends_saying_nothing() {
    let _one = one_at_a_time();
    let (_folder, program) = bridge(&[]);
    let program_that_ends = program.with_file_name("ends");
    std::fs::write(&program_that_ends, "#!/bin/sh\nexit 255\n").unwrap();
    std::fs::set_permissions(&program_that_ends, std::fs::Permissions::from_mode(0o755)).unwrap();
    let refused = block_on(ssh::open(
        &program_that_ends,
        &HashMap::new(),
        &target(),
        HOME,
    ))
    .err()
    .expect("refused");
    assert_eq!(refused.reason, "HostUnavailable");
}

/// A program that says `words` on its stderr and ends, as OpenSSH and wsl.exe do where they fail.
fn failing(words: &str) -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("ssh");
    std::fs::write(
        &program,
        format!("#!/bin/sh\necho '{words}' >&2\nexit 255\n"),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    (folder, program)
}

#[test]
fn says_why_openssh_or_wsl_failed_and_nothing_of_what_it_printed() {
    let _one = one_at_a_time();
    for (words, reason) in [
        ("Host key verification failed.", "SshHostKeyRejected"),
        (
            "me@secret-host: Permission denied (publickey).",
            "SshAuthenticationFailed",
        ),
    ] {
        let (_folder, program) = failing(words);
        let refused = block_on(ssh::open(&program, &HashMap::new(), &target(), HOME))
            .err()
            .expect("refused");
        assert_eq!(refused.reason, reason);
        assert!(!format!("{refused:?}").contains("secret-host"));
    }
    let distro = WslTarget {
        distro: "Ubuntu".into(),
        user: None,
    };
    let (_folder, program) = failing("Error code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND");
    let refused = block_on(wsl::open(&program, &HashMap::new(), &distro, HOME))
        .err()
        .expect("refused");
    assert_eq!(refused.reason, "WslDistroMissing");
    let nowhere = PathBuf::from("/nowhere/ssh");
    let refused = block_on(ssh::open(&nowhere, &HashMap::new(), &target(), HOME))
        .err()
        .expect("refused");
    assert_eq!(refused.reason, "SshUnavailable");
}

#[test]
fn goes_on_as_the_socket_of_a_release_that_knows_no_owner() {
    let _one = one_at_a_time();
    let key = DeviceKey::create().unwrap();
    // It refuses the option and ends; asked again without it, it is the account's socket.
    let (folder, socket) = playing(&[
        Step::Write(authenticated(HOME, "socket")),
        Step::Write("[0]".into()),
    ]);
    let program = folder.path().join("older");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\ncase \"$*\" in *--device-id*) echo '--device-id requires revoke-device' >&2; exit 2;; esac\nexec '{}' \"$@\"\n",
            socket.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let bridged = block_on(ssh::connect(
        &program,
        &HashMap::new(),
        &target(),
        HOME,
        Some((OWNER, &key)),
    ))
    .unwrap();
    assert_eq!(bridged.identity.role, ClientRole::Socket);
}

#[test]
fn takes_a_distros_workspace_through_wsl_exes_bridge_as_its_socket() {
    let _one = one_at_a_time();
    let (folder, program) = playing(&[
        Step::Write(authenticated(HOME, "socket")),
        Step::Write("[0]".into()),
    ]);
    let distro = WslTarget {
        distro: "Ubuntu".into(),
        user: Some("althar".into()),
    };
    let bridged = block_on(wsl::open(&program, &HashMap::new(), &distro, HOME)).unwrap();
    assert_eq!(bridged.identity.role, ClientRole::Socket);
    let arguments = std::fs::read_to_string(folder.path().join("arguments")).unwrap();
    assert!(
        arguments.contains("Ubuntu") && arguments.contains("connect-stdio"),
        "{arguments}"
    );
    let (_folder, program) = playing(&[Step::Write(format!(
        r#"{{"type":"BridgeRejected","protocol":1,"reason":"ApiVersionMismatch","apiVersion":{}}}"#,
        API_VERSION + 1
    ))]);
    let refused = block_on(wsl::open(&program, &HashMap::new(), &distro, HOME))
        .err()
        .expect("refused");
    assert_eq!(refused.reason, "ApiVersionMismatch");
}
