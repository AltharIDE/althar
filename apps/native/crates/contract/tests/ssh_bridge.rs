//! A workspace reached over OpenSSH's stdio (`@althar/transport-node`'s `ssh/bridgeProtocol.ts`): the bridge's first frame
//! says who the workspace took the connection for, the workspace's ready follows, and a refusal is said as the client's
//! error, for another API version which of the two to update. OpenSSH is a stand-in here, which plays the bridge.

#![cfg(unix)]

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use althar_contract::transport::ssh::{self, SshTarget};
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

/// An `ssh` that writes the frames given, each its JSON as the wire has it, then waits for its input to close.
fn bridge(frames: &[String]) -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("ssh");
    // Each frame's body as the wire has it, in hex.
    let frames = frames
        .iter()
        .map(|frame| {
            let value: serde_json::Value = serde_json::from_str(frame).unwrap();
            let body = althar_contract::wire::encode_json(&value).unwrap();
            let hex: String = body.iter().map(|byte| format!("{byte:02x}")).collect();
            format!("'{hex}'")
        })
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        &program,
        format!(
            "#!/usr/bin/env python3\nimport sys, struct\nfor frame in [{frames}]:\n    body = bytes.fromhex(frame)\n    sys.stdout.buffer.write(struct.pack('>I', len(body)) + body)\nsys.stdout.flush()\nsys.stdin.buffer.read()\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    (folder, program)
}

fn target() -> SshTarget {
    SshTarget {
        target: "fixture".into(),
        ..Default::default()
    }
}

fn authenticated(workspace: &str, role: &str) -> String {
    format!(
        r#"{{"type":"Authenticated","identity":{{"workspaceId":"{workspace}","actorId":"act_{a}","deviceId":"dev_{d}","role":"{role}"}},"apiVersion":{API_VERSION}}}"#,
        a = "3".repeat(32),
        d = "2".repeat(32),
    )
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
    for frames in [
        vec![authenticated(other, "socket"), "[0]".into()],
        vec![authenticated(HOME, "window"), "[0]".into()],
    ] {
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
