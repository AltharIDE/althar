//! The errands of a release, watched on the merge line's sweep with no agent at work (packages/runtime/tests/connections/
//! errands/errandHeld.test.ts): done by someone else, they are done; out of reach, they close, saying why; held, they
//! settle by themselves. That their threads are woken is held to the TypeScript's by the harness's scenarios.

use althar_connectors::code_hosts::releases::Publishing;
use althar_connectors::model::{CheckState, CodeHost, Product};
use althar_connectors::testing::{FakeGate, FakeRun, FakeServiceOptions};
use serde_json::{Value, json};

use crate::pull_tools::hosted;
use crate::stage::Stage;

const PATH: [&str; 2] = ["meridian", "api"];
const COMMIT: &str = "5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e";
const TAG: &str = "v0.7.0";
const STANDS: &str = "SELECT state FROM errands";
const STEPS: &str = "SELECT step_key || ' ' || state FROM errand_steps ORDER BY position";

async fn released() -> Stage {
    let stage = hosted(FakeServiceOptions::of(Product::GitHub)).await;
    stage.word();
    stage.line.begin();
    stage
}

async fn sweeps(stage: &Stage) {
    let background = &stage.home.background;
    background.tick("MergeLine.tick").await.unwrap();
    background.settled().await;
}

fn approves() -> Value {
    json!({
        "key": "approve", "tool": "approve_release_run", "target": "meridian/api tag v0.7.0 approval",
        "request": { "tag": TAG, "workflow": "release", "gate": "release" }, "waits": [{ "kind": "run", "target": TAG }],
    })
}

fn publishes() -> Value {
    json!({
        "key": "publish", "tool": "publish_release", "target": "meridian/api release v0.7.0", "request": { "tag": TAG },
        "waits": [{ "kind": "draft", "target": TAG }],
    })
}

fn run(state: Option<CheckState>, approvable: bool) -> FakeRun {
    FakeRun {
        reference: TAG.to_owned(),
        name: Some("release".to_owned()),
        state,
        gates: vec![FakeGate {
            name: "release".to_owned(),
            kind: None,
            approvable,
        }],
    }
}

#[tokio::test]
async fn what_someone_else_published_is_done_and_its_errand_with_it() {
    let stage = released().await;
    stage.host.tag_by_hand(&PATH, TAG, COMMIT);
    stage.keeps(json!([publishes()])).await;
    sweeps(&stage).await;
    assert_eq!(stage.column::<String>(STANDS), ["open"]);
    stage.host.draft_release(&PATH, TAG, &["api.zip"]);
    let path = PATH.map(str::to_owned);
    let repository = stage.host.repository(&path).await.unwrap();
    let theirs = Publishing {
        name: None,
        notes: None,
        files: None,
    };
    let host: &dyn CodeHost = stage.host.as_ref();
    host.publish_release(&repository, TAG, &theirs)
        .await
        .unwrap();
    stage.later(600).await;
    sweeps(&stage).await;
    assert_eq!(stage.column::<String>(STANDS), ["done"]);
    assert_eq!(stage.column::<String>(STEPS), ["publish done"]);
    assert_eq!(stage.host.published(), [TAG]);
}

#[tokio::test]
async fn an_approval_only_the_person_can_give_is_said_once_and_an_ended_run_closes_the_errand() {
    let stage = released().await;
    stage.host.tag_by_hand(&PATH, TAG, COMMIT);
    let waiting = stage.host.start_run(&PATH, run(None, false));
    stage.keeps(json!([approves(), publishes()])).await;
    stage.told();
    let before = stage.lines().len();
    for _ in 0..3 {
        stage.later(600).await;
        sweeps(&stage).await;
    }
    assert_eq!(stage.lines().len(), before + 1, "{:?}", stage.lines());
    assert_eq!(stage.column::<String>(STANDS), ["open"]);
    // It failed before it was given: nothing it kept can go on.
    stage.host.finish_run(&waiting.id, CheckState::Failed);
    stage.later(600).await;
    sweeps(&stage).await;
    assert_ne!(stage.column::<String>(STANDS), ["open"]);
    assert!(stage.host.approvals().is_empty());
}
