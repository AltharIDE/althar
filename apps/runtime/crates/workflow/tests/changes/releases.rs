//! What the release tools say of each kind of host, and where its answer is lost: what the harness's scenarios (packages/
//! runtime-conformance/scenarios/releases.ts), whose one host is GitHub's, can't hold to the TypeScript's. The same as
//! packages/runtime/tests/workflow/pullRequests/coordinatorReleases.test.ts.

use althar_connectors::model::{CheckState, Product};
use althar_connectors::testing::{FakeGate, FakeRun, FakeServiceOptions};
use serde_json::{Value, json};

use crate::pull_tools::{asked, hosted, loses};
use crate::stage::Stage;

const PATH: [&str; 2] = ["meridian", "api"];
const COMMIT: &str = "5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e";
const TAG: &str = "v0.7.0";

async fn on(product: Product) -> Stage {
    hosted(FakeServiceOptions::of(product)).await
}

fn tagged() -> Value {
    json!({ "tag": TAG })
}

fn run(name: &str, state: CheckState) -> FakeRun {
    FakeRun {
        reference: TAG.to_owned(),
        name: Some(name.to_owned()),
        state: Some(state),
        gates: Vec::new(),
    }
}

/// What a tool says, which holds each of `words`.
async fn says(stage: &Stage, tool: &str, input: Value, words: &[&str]) -> String {
    let said = stage.calls(tool, input).await.unwrap();
    for words in words {
        assert!(said.contains(words), "{words:?} isn't in {said:?}");
    }
    said
}

#[tokio::test]
async fn gitlab_makes_a_release_rather_than_drafts_one() {
    let stage = on(Product::GitLab).await;
    says(
        &stage,
        "read_release",
        tagged(),
        &["meridian/api has no tag v0.7.0.", "No CI run on v0.7.0."],
    )
    .await;
    stage.host.tag_by_hand(&PATH, TAG, COMMIT);
    let there = [
        "The tag v0.7.0 is on 5ca1ab1e on meridian/api.",
        "GitLab has no drafts: publish_release makes it, which is publishing it.",
        "No CI run on v0.7.0 yet.",
    ];
    says(&stage, "read_release", tagged(), &there).await;
    let deploy = FakeRun {
        gates: vec![FakeGate {
            name: "production".to_owned(),
            kind: None,
            approvable: false,
        }],
        ..run("deploy", CheckState::Passed)
    };
    stage.host.start_run(&PATH, deploy);
    let theirs = "waits for production, which the connected account can't approve: another of its reviewers approves it, at https://";
    says(&stage, "read_release", tagged(), &[theirs]).await;
    let none = "None of the runs on v0.7.0 failed (deploy: passed), so nothing runs again.";
    says(&stage, "rerun_failed_jobs", tagged(), &[none]).await;
    let lint = json!({ "tag": TAG, "workflow": "lint" });
    let none = "No run on v0.7.0 of lint, so nothing to run again.";
    says(&stage, "rerun_failed_jobs", lint, &[none]).await;
    says(
        &stage,
        "read_release_steps",
        json!({}),
        &["GitLab has no drafts: making the release is publishing it"],
    )
    .await;
}

#[tokio::test]
async fn bitbucket_cloud_has_downloads_and_runs_a_pipeline_again_whole() {
    let stage = on(Product::BitbucketCloud).await;
    says(
        &stage,
        "read_release",
        tagged(),
        &["No tag v0.7.0, so no release."],
    )
    .await;
    stage.host.tag_by_hand(&PATH, TAG, COMMIT);
    let there =
        "Bitbucket Cloud has no releases: the tag v0.7.0 is there, and Downloads holds no files.";
    says(&stage, "read_release", tagged(), &[there]).await;
    let failed = stage
        .host
        .start_run(&PATH, run("release", CheckState::Failed));
    let whole = "again (Bitbucket runs the pipeline again whole, on the same commit).";
    says(&stage, "rerun_failed_jobs", tagged(), &[whole]).await;
    assert_eq!(stage.host.rerun_runs(), [failed.id]);
    let step = FakeRun {
        gates: vec![FakeGate {
            name: "Deploy".to_owned(),
            kind: None,
            approvable: true,
        }],
        ..run("ship", CheckState::Queued)
    };
    stage.host.start_run(&PATH, step);
    let theirs = "waits for the manual step Deploy: Bitbucket has no API to run one, so the person runs it from https://";
    says(&stage, "read_release", tagged(), &[theirs]).await;
    says(
        &stage,
        "read_release_steps",
        json!({}),
        &["the tag, then its files in Downloads"],
    )
    .await;
}

#[tokio::test]
async fn bitbucket_data_center_s_tag_is_its_release() {
    let stage = on(Product::BitbucketDataCenter).await;
    stage.host.tag_by_hand(&PATH, TAG, COMMIT);
    let is_it = "Bitbucket Data Center has no releases: the tag v0.7.0 is the release";
    says(&stage, "read_release", tagged(), &[is_it]).await;
    stage
        .host
        .start_run(&PATH, run("jenkins", CheckState::Failed));
    let elsewhere = stage.calls("rerun_failed_jobs", tagged()).await;
    assert!(elsewhere.unwrap_err().contains("another service"));
    let nowhere = json!({ "repository": "nowhere" });
    let refused = stage
        .calls("read_release_steps", nowhere)
        .await
        .unwrap_err();
    assert_eq!(
        refused,
        "The project’s repositories are api. Name one of those."
    );
}

#[tokio::test]
async fn failed_jobs_whose_answer_was_lost_are_said_as_not_known() {
    let stage = on(Product::GitHub).await;
    stage
        .host
        .start_run(&PATH, run("release", CheckState::Failed));
    loses(&stage, "rerunFailed");
    let said = stage.calls("rerun_failed_jobs", tagged()).await;
    assert_eq!(
        said.unwrap_err(),
        "Althar couldn't tell whether release runs again: The answer didn't come back. Read it with read_release before you ask for it again."
    );
}

#[tokio::test]
async fn one_its_host_may_not_have_let_go_of_is_said_as_not_known() {
    let stage = on(Product::GitHub).await;
    stage.host.merge_queue();
    stage.host.enqueue_by_hand(1);
    let one = json!({ "pull_request": 1 });
    loses(&stage, "leaveQueue");
    let unknown = "GitHub didn’t say whether it took PR #1 out: the person looks on ";
    says(&stage, "leave_queue", one.clone(), &[unknown]).await;
    says(
        &stage,
        "leave_queue",
        one.clone(),
        &["Took PR #1 out of main’s merge queue."],
    )
    .await;
    assert_eq!(asked(&stage, "leaveQueue"), 2);
    says(
        &stage,
        "leave_queue",
        one,
        &["PR #1 is in no queue, train or line."],
    )
    .await;
}
