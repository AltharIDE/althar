//! The places a remote workspace is watched from (`data/checkedWatch.test.ts`).

use althar_window::data::checked_watch::checked_positions;
use serde_json::{Value, json};

const WORKSPACE: &str = "home_11111111111111111111111111111111";
const PROJECT: &str = "proj_66666666666666666666666666666666";

fn place(log: &str, sequence: i64, digit: &str) -> Value {
    json!({
        "log": log,
        "sequence": sequence,
        "checkpoint": if sequence == 0 { Value::Null } else { Value::String(digit.repeat(32)) },
    })
}

/// The workspace's places, as a read says them.
fn positions(logs: Vec<Value>) -> Value {
    json!({ "workspaceId": WORKSPACE, "logs": logs })
}

#[test]
fn refuses_another_workspace_unscoped_cursors_and_malformed_history_markers() {
    assert!(checked_positions(&json!(7), WORKSPACE).is_err());
    assert!(checked_positions(&json!([place(WORKSPACE, 0, "2")]), WORKSPACE).is_err());
    let other = "home_33333333333333333333333333333333";
    let refused = checked_positions(&positions(vec![place(WORKSPACE, 0, "2")]), other)
        .expect_err("another workspace's");
    assert!(refused.message.contains("another workspace"));
    let mut sequenced = place(WORKSPACE, 1, "2");
    sequenced["checkpoint"] = Value::Null;
    let mut bad = place(WORKSPACE, 1, "2");
    bad["checkpoint"] = json!("bad");
    let mut early = place(WORKSPACE, 0, "2");
    early["checkpoint"] = json!("1".repeat(32));
    let mut unscoped = place(WORKSPACE, 0, "2");
    unscoped["log"] = json!("unscoped");
    for value in [early, sequenced, bad, unscoped] {
        assert!(
            checked_positions(&positions(vec![value.clone()]), WORKSPACE).is_err(),
            "{value}"
        );
    }
    let good = positions(vec![place(WORKSPACE, 3, "2"), place(PROJECT, 0, "2")]);
    let checked = checked_positions(&good, WORKSPACE).expect("places a log can have");
    assert_eq!(serde_json::to_value(&checked).unwrap(), good);
}
