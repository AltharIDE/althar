//! What a part shows on another computer's workspace (the renderer's `workspaceWindow.test.tsx`, "offers to update a
//! workspace of an older release where it hasn't a call a part needs, and says why not otherwise").

use althar_contract::ConnectionInfo;
use althar_contract::generated::calls::CALLS;
use althar_window::features::workspaces::holds::{Holding, holding};
use serde_json::json;

/// A socket's connection to a workspace that has `has` and lists `calls` for it.
fn socket(calls: &[&str], has: &[&str]) -> ConnectionInfo {
    serde_json::from_value(json!({
        "apiVersion": 2,
        "appVersion": "1.0.0",
        "calls": calls,
        "has": has,
        "hostDeviceId": format!("dev_{}", "2".repeat(32)),
        "identity": {
            "actorId": "person_1",
            "deviceId": format!("dev_{}", "3".repeat(32)),
            "role": "socket",
            "workspaceId": format!("home_{}", "1".repeat(32)),
        },
        "positions": { "logs": [], "workspaceId": format!("home_{}", "1".repeat(32)) },
    }))
    .expect("a connection's information")
}

fn every() -> Vec<&'static str> {
    CALLS.iter().map(|rules| rules.tag).collect()
}

fn socket_calls() -> Vec<&'static str> {
    CALLS
        .iter()
        .filter(|rules| rules.socket)
        .map(|rules| rules.tag)
        .collect()
}

fn without(tags: &[&'static str], gone: &[&str]) -> Vec<&'static str> {
    tags.iter()
        .copied()
        .filter(|tag| !gone.contains(tag))
        .collect()
}

#[test]
fn offers_an_older_workspace_its_update_where_it_hasnt_a_call_a_part_needs_and_says_why_not_otherwise()
 {
    // A workspace that has neither GetMachine nor GetPlaces, being older.
    let gone = ["GetMachine", "GetPlaces"];
    let older = socket(&without(&socket_calls(), &gone), &without(&every(), &gone));
    assert_eq!(holding(Some(&older), &["GetMachine"], &[]), Holding::Behind);
    assert_eq!(
        holding(Some(&older), &[], &["GetPlaces"]),
        Holding::Held { behind: true }
    );
    // So does one that has a call yet, of a release before a socket could make it, doesn't list it.
    let before = socket(&without(&socket_calls(), &["SetProjectRules"]), &every());
    assert_eq!(
        holding(Some(&before), &[], &["SetProjectRules"]),
        Holding::Held { behind: true }
    );
    // A call no window on another computer may make is kept on the workspace, whatever its age.
    let neither = socket(&socket_calls(), &without(&every(), &["ListEditors"]));
    assert_eq!(
        holding(Some(&neither), &["ListEditors"], &[]),
        Holding::Unshown
    );
    assert_eq!(
        holding(Some(&neither), &[], &["ListEditors"]),
        Holding::Held { behind: false }
    );
    // Every call taken, the part is itself; so is any in this computer's own window.
    let newest = socket(&socket_calls(), &every());
    assert_eq!(
        holding(Some(&newest), &["GetMachine"], &["GetPlaces"]),
        Holding::Itself
    );
    assert_eq!(
        holding(None, &["ListEditors"], &["ListEditors"]),
        Holding::Itself
    );
}
