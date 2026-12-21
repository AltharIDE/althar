//! A window on another computer's workspace opens the workspace's files in an editor here that works on a folder over SSH,
//! by that editor's own links; a workspace in a WSL distro on this PC, in one with WSL's extension, by the distro's name.
//! As `apps/desktop/tests/main/workspaces/editors.test.ts` tests it.

use althar_contract::transport::ssh::SshTarget;
use althar_contract::transport::wsl::WslTarget;
use althar_shell::workspaces::editors::{
    Editor, editors_in_wsl, editors_over_ssh, is_workspace_place, links_in_wsl, links_over_ssh,
    remote_ssh_authority,
};

fn editors(list: &[(&str, &str)]) -> Vec<Editor> {
    list.iter()
        .map(|(id, name)| Editor {
            id: (*id).into(),
            name: (*name).into(),
        })
        .collect()
}

fn ids(list: Vec<Editor>) -> Vec<String> {
    list.into_iter().map(|one| one.id).collect()
}

fn ssh(target: &str, port: Option<u16>) -> SshTarget {
    SshTarget {
        target: target.into(),
        port,
        ..Default::default()
    }
}

#[test]
fn offers_only_the_editors_here_that_open_a_folder_over_ssh() {
    let here = editors(&[
        ("cursor", "Cursor"),
        ("xcode", "Xcode"),
        ("zed", "Zed"),
        ("finder", "Finder"),
    ]);
    assert_eq!(ids(editors_over_ssh(&here)), ["cursor", "zed"]);
}

#[test]
fn names_the_workspace_as_the_person_wrote_it_or_by_its_parts_where_a_link_cant_carry_it() {
    assert_eq!(
        remote_ssh_authority(&ssh("runner-1", None)),
        "ssh-remote+runner-1"
    );
    assert_eq!(
        remote_ssh_authority(&ssh("me@runner-1", None)),
        "ssh-remote+me@runner-1"
    );
    let authority = remote_ssh_authority(&ssh("me@runner-1", Some(2222)));
    let hex = authority.strip_prefix("ssh-remote+").unwrap();
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect();
    let parts: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        parts,
        serde_json::json!({ "hostName": "runner-1", "user": "me", "port": 2222 })
    );
    // As JSON.stringify orders them.
    assert_eq!(bytes, br#"{"hostName":"runner-1","user":"me","port":2222}"#);
}

#[test]
fn opens_the_folder_then_the_file_at_its_line_by_each_editors_links() {
    let one = ssh("runner-1", None);
    assert_eq!(
        links_over_ssh(
            "cursor",
            &one,
            "/srv/t1",
            Some("/srv/t1/src/a b.ts"),
            Some(12)
        ),
        [
            "cursor://vscode-remote/ssh-remote+runner-1/srv/t1",
            "cursor://vscode-remote/ssh-remote+runner-1/srv/t1/src/a%20b.ts:12",
        ]
    );
    assert_eq!(
        links_over_ssh("vscode", &one, "/srv/t1", None, None),
        ["vscode://vscode-remote/ssh-remote+runner-1/srv/t1"]
    );
    assert_eq!(
        links_over_ssh(
            "zed",
            &ssh("me@runner-1", Some(2222)),
            "/srv/t1",
            Some("/srv/t1/x.ts"),
            None
        ),
        [
            "zed://ssh/me@runner-1:2222/srv/t1",
            "zed://ssh/me@runner-1:2222/srv/t1/x.ts:1"
        ]
    );
    assert!(links_over_ssh("xcode", &one, "/srv/t1", None, None).is_empty());
}

#[test]
fn offers_for_a_distro_on_this_pc_only_the_editors_of_vs_codes_family_which_open_a_folder_through_wsl()
 {
    let here = editors(&[
        ("vscode", "Visual Studio Code"),
        ("zed", "Zed"),
        ("windsurf", "Windsurf"),
        ("explorer", "File Explorer"),
    ]);
    assert_eq!(ids(editors_in_wsl(&here)), ["vscode", "windsurf"]);
}

#[test]
fn opens_a_distros_folder_then_its_file_at_a_line_by_the_distros_name() {
    let wsl = WslTarget {
        distro: "Ubuntu-24.04".into(),
        user: Some("althar".into()),
    };
    assert_eq!(
        links_in_wsl(
            "vscode",
            &wsl,
            "/home/althar/t1",
            Some("/home/althar/t1/src/a#b.ts"),
            Some(7)
        ),
        [
            "vscode://vscode-remote/wsl+Ubuntu-24.04/home/althar/t1",
            "vscode://vscode-remote/wsl+Ubuntu-24.04/home/althar/t1/src/a%23b.ts:7",
        ]
    );
    let debian = WslTarget {
        distro: "Debian".into(),
        user: None,
    };
    assert_eq!(
        links_in_wsl("cursor", &debian, "/srv/t1", None, None),
        ["cursor://vscode-remote/wsl+Debian/srv/t1"]
    );
    assert!(links_in_wsl("zed", &wsl, "/srv/t1", None, None).is_empty());
    assert!(links_in_wsl("explorer", &wsl, "/srv/t1", None, None).is_empty());
}

#[test]
fn opens_only_an_absolute_place_on_the_workspace_and_a_file_inside_its_folder() {
    assert!(is_workspace_place(Some("/srv/t1"), Some(None)));
    assert!(is_workspace_place(
        Some("/srv/t1"),
        Some(Some("/srv/t1/a.ts"))
    ));
    assert!(!is_workspace_place(Some("srv/t1"), Some(None)));
    assert!(!is_workspace_place(
        Some("/srv/t1"),
        Some(Some("/etc/passwd"))
    ));
    assert!(!is_workspace_place(
        Some("/srv/t1"),
        Some(Some("/srv/t10/a.ts"))
    ));
    // The TS's `42`: not a string.
    assert!(!is_workspace_place(None, Some(None)));
}
