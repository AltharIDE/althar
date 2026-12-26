//! The workspaces saved on this computer (apps/desktop/tests/workspaces/workspaces.test.ts, "saved workspaces"): kept
//! whole across changes, the same workspace reached the same way saved once, nothing but connection settings taken, and a
//! file that isn't safe to read refused and never written over.

use althar_client::elsewhere::model::{Reach, RemoteWorkspace};
use althar_client::elsewhere::store::{
    SavedWorkspaces, setup_target, workspace_name, workspace_target, wsl_target,
};
use althar_contract::transport::ssh::SshTarget;
use althar_contract::transport::wsl::WslTarget;
use serde_json::{Value, json};

fn workspace_id() -> String {
    format!("home_{}", "1".repeat(32))
}

fn other_id() -> String {
    format!("home_{}", "a".repeat(32))
}

fn remote(digit: &str) -> RemoteWorkspace {
    RemoteWorkspace {
        id: format!("remote_{}", digit.repeat(32)),
        name: "VPS".into(),
        workspace_id: workspace_id(),
        reach: Reach::Ssh {
            ssh: SshTarget {
                target: "fixture".into(),
                ..Default::default()
            },
        },
    }
}

fn on(workspace: RemoteWorkspace, target: &str) -> RemoteWorkspace {
    RemoteWorkspace {
        reach: Reach::Ssh {
            ssh: SshTarget {
                target: target.into(),
                ..Default::default()
            },
        },
        ..workspace
    }
}

/// A saved workspace as homes.json keeps it, its id named `homeId`.
fn stored(workspace: &RemoteWorkspace) -> Value {
    let mut value = serde_json::to_value(workspace).unwrap();
    let object = value.as_object_mut().unwrap();
    let id = object.remove("workspaceId").unwrap();
    object.insert("homeId".into(), id);
    value
}

fn file(root: &std::path::Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(root.join("homes.json")).unwrap()).unwrap()
}

fn profile() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    root
}

#[test]
fn atomically_preserves_concurrent_choices_deduplicates_connections_and_forgets_only_local_settings()
 {
    let root = profile();
    let store = SavedWorkspaces::new(root.path());
    assert_eq!(store.list().unwrap(), vec![]);
    store.save(&remote("4")).unwrap();
    store.save(&on(remote("5"), "other-host")).unwrap();
    assert_eq!(store.list().unwrap().len(), 2);
    let mut again = remote("6");
    again.name = "Another label".into();
    assert_eq!(store.save(&again).unwrap(), remote("4"));
    store.forget(&remote("4").id).unwrap();
    let ids: Vec<String> = store
        .list()
        .unwrap()
        .into_iter()
        .map(|one| one.id)
        .collect();
    assert_eq!(ids, vec![remote("5").id]);
}

#[test]
fn reads_what_a_change_wrote_once_it_is_made() {
    // Electron's "never replaces the file while a read has it open": each call here is whole before the next, so a read
    // never stands beside a write; what it reads after a rename is the renamed workspace.
    let root = profile();
    let store = SavedWorkspaces::new(root.path());
    store.save(&remote("4")).unwrap();
    assert_eq!(
        store.rename(&remote("4").id, "Renamed").unwrap().name,
        "Renamed"
    );
    let mut renamed = remote("4");
    renamed.name = "Renamed".into();
    assert_eq!(store.list().unwrap(), vec![renamed]);
    let leftovers: Vec<_> = std::fs::read_dir(root.path())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "no file of a write is left");
}

#[test]
fn refuses_malformed_linked_exposed_or_oversized_files_without_replacing_them() {
    let root = profile();
    let store = SavedWorkspaces::new(root.path());
    let path = root.path().join("homes.json");
    let twice =
        json!({ "version": 1, "homes": [stored(&remote("4")), stored(&remote("4"))] }).to_string();
    let big = "x".repeat(384 * 1024 + 1);
    for content in ["private invalid JSON", "{}", big.as_str(), twice.as_str()] {
        write_private(&path, content);
        let refused = store.save(&remote("4")).unwrap_err();
        assert!(refused.contains("could not be read safely"), "{refused}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
    }
    std::fs::remove_file(&path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let outside = root.path().join("outside");
        write_private(&outside, &json!({ "version": 1, "homes": [] }).to_string());
        std::os::unix::fs::symlink(&outside, &path).unwrap();
        assert!(store.list().unwrap_err().contains("safely"));
        std::fs::remove_file(&path).unwrap();
        std::fs::hard_link(&outside, &path).unwrap();
        assert!(store.list().unwrap_err().contains("safely"));
        std::fs::remove_file(&path).unwrap();
        write_private(&path, &json!({ "version": 1, "homes": [] }).to_string());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(store.list().unwrap_err().contains("safely"));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(store.list().unwrap_err().contains("safely"));
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(store.list().unwrap(), vec![]);
    }
}

fn write_private(path: &std::path::Path, content: &str) {
    let _ = std::fs::remove_file(path);
    std::fs::write(path, content).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
}

#[test]
fn validates_literal_connection_settings_and_rejects_credential_fields_or_shell_fragments() {
    assert_eq!(workspace_name(&json!("  My host ")).unwrap(), "My host");
    let long = "x".repeat(121);
    for name in [json!(""), json!(long), json!("unsafe\nname"), Value::Null] {
        assert!(workspace_name(&name).is_err(), "{name}");
    }
    for target in [
        json!({ "target": "-oProxyCommand=bad" }),
        json!({ "target": "host;bad" }),
        json!({ "target": "host", "password": "private" }),
        json!({ "target": "host", "profile": "relative" }),
        json!({ "target": "host", "port": 0 }),
        Value::Null,
    ] {
        assert!(workspace_target(&target).is_err(), "{target}");
    }
    assert_eq!(
        workspace_target(
            &json!({ "target": "user@fixture", "profile": "/literal ' $profile", "port": 2222 })
        )
        .unwrap(),
        SshTarget {
            target: "user@fixture".into(),
            profile: Some("/literal ' $profile".into()),
            port: Some(2222),
            ..Default::default()
        }
    );
}

#[test]
fn keeps_a_wsl_distros_workspace_apart_from_the_others_where_a_release_that_knows_none_passes_it_by()
 {
    let root = profile();
    let store = SavedWorkspaces::new(root.path());
    let distro = RemoteWorkspace {
        id: format!("remote_{}", "7".repeat(32)),
        name: "Ubuntu".into(),
        workspace_id: other_id(),
        reach: Reach::Wsl {
            wsl: WslTarget {
                distro: "Ubuntu".into(),
                user: Some("althar".into()),
            },
        },
    };
    store.save(&remote("4")).unwrap();
    store.save(&distro).unwrap();
    let kept = file(root.path());
    assert_eq!(kept["version"], 2);
    assert_eq!(kept["homes"], json!([stored(&remote("4"))]));
    assert_eq!(
        kept["wsl"],
        json!([{ "id": distro.id, "name": "Ubuntu", "homeId": other_id(), "wsl": { "distro": "Ubuntu", "user": "althar" } }])
    );
    assert_eq!(store.list().unwrap(), vec![remote("4"), distro.clone()]);
    // The same distro saved again is the workspace already kept, as a host is.
    let again = RemoteWorkspace {
        id: format!("remote_{}", "8".repeat(32)),
        name: "Again".into(),
        ..distro.clone()
    };
    assert_eq!(store.save(&again).unwrap(), distro);
    store.forget(&remote("4").id).unwrap();
    assert_eq!(file(root.path())["homes"], json!([]));
    assert_eq!(store.list().unwrap(), vec![distro.clone()]);
    store.forget(&distro.id).unwrap();
    assert!(file(root.path()).get("wsl").is_none());
}

#[test]
fn takes_a_distro_and_its_user_only_as_names_wsl_exe_reads_as_they_are() {
    assert_eq!(
        wsl_target(&json!({ "distro": "Ubuntu-24.04" })).unwrap(),
        WslTarget {
            distro: "Ubuntu-24.04".into(),
            user: None
        }
    );
    assert_eq!(
        wsl_target(&json!({ "distro": "Debian", "user": "althar" })).unwrap(),
        WslTarget {
            distro: "Debian".into(),
            user: Some("althar".into())
        }
    );
    let long = "x".repeat(65);
    for target in [
        json!({ "distro": "" }),
        json!({ "distro": "-d other" }),
        json!({ "distro": "Ubuntu; calc" }),
        json!({ "distro": long }),
        json!({ "distro": "Ubuntu", "user": "root --exec bad" }),
        json!({ "distro": "Ubuntu", "user": "-u" }),
        json!({ "distro": "Ubuntu", "password": "private" }),
    ] {
        assert!(wsl_target(&target).is_err(), "{target}");
    }
    assert!(
        setup_target(&json!({ "distro": "Ubuntu" }))
            .unwrap()
            .is_wsl()
    );
    assert_eq!(
        setup_target(&json!({ "target": "user@fixture" }))
            .unwrap()
            .name(),
        "user@fixture"
    );
    assert!(setup_target(&json!({ "distro": "Ubuntu", "target": "host" })).is_err());
}

#[test]
fn reads_a_file_of_the_first_version_and_writes_the_second() {
    let root = profile();
    let store = SavedWorkspaces::new(root.path());
    write_private(
        &root.path().join("homes.json"),
        &json!({ "version": 1, "homes": [stored(&remote("4"))] }).to_string(),
    );
    assert_eq!(store.list().unwrap(), vec![remote("4")]);
    store.rename(&remote("4").id, "Kept").unwrap();
    assert_eq!(file(root.path())["version"], 2);
}

#[test]
fn keeps_a_paired_workspaces_relay_names_as_it_says_them() {
    let root = profile();
    let store = SavedWorkspaces::new(root.path());
    let paired: RemoteWorkspace = serde_json::from_value(json!({
        "id": format!("remote_{}", "9".repeat(32)),
        "name": "Paired",
        "workspaceId": workspace_id(),
        "https": {
            "origin": "https://example.com:8443",
            "homeId": workspace_id(),
            "deviceId": format!("dev_{}", "3".repeat(32)),
            "tlsKeyPin": "ab".repeat(32),
        },
    }))
    .unwrap();
    store.save(&paired).unwrap();
    let names = ["1", "2"].map(|of| format!("h-{}.eu.relay.example.com", of.repeat(32)));
    store.relayed(&paired.id, &names).unwrap();
    assert_eq!(
        file(root.path())["homes"][0]["https"]["relays"],
        json!(names)
    );
    // The file with a name no relay has isn't taken, as Electron takes none of it.
    let mut wrong = paired.clone();
    if let Reach::Https { https } = &mut wrong.reach {
        https.relays = Some(vec!["one".into()]);
    }
    assert!(store.save(&wrong).is_err());
    store.relayed(&paired.id, &[]).unwrap();
    assert!(
        file(root.path())["homes"][0]["https"]
            .get("relays")
            .is_none()
    );
    // An address that isn't an origin, or a workspace's id not its own, isn't kept.
    let mut elsewhere = paired.clone();
    if let Reach::Https { https } = &mut elsewhere.reach {
        https.origin = "https://example.com/path".into();
    }
    assert!(store.save(&elsewhere).is_err());
}
