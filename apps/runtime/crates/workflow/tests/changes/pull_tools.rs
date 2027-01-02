//! What agents do on the code host to pull requests, with their tools, where its answer is lost or it can't: what the harness's
//! scenarios (packages/runtime-conformance/scenarios/pullRequestActs.ts) can't hold to the TypeScript's, which says less there.

use althar_connectors::errors::Reason;
use althar_connectors::model::{CheckState, Product};
use althar_connectors::testing::{FakeCheck, FakeFailure, FakeServiceOptions};
use serde_json::json;

use crate::stage::{LINK, Stage, check};
use crate::support::home::PROJECT;

pub fn asked(stage: &Stage, method: &str) -> usize {
    let calls = stage.host.calls();
    calls.iter().filter(|call| *call == method).count()
}

/// Its project's one repository is the host's, as the coordinator's tools find it.
pub async fn hosted(options: FakeServiceOptions) -> Stage {
    let stage = Stage::on(options).await;
    stage.run(&format!(
        r#"INSERT INTO repository_bindings (id, project_id, slug, role, display_name, remote_fingerprints, created_at)
             VALUES ('repo_00000000000000000000000000000001', '{PROJECT}', 'api', 'primary', 'api',
               '["https://github.com/meridian/api.git"]', '2026-11-02T08:00:00.000Z');
           UPDATE connections SET state = 'ready';"#
    ));
    stage
}

/// The host does what it is asked next and its answer is lost.
pub fn loses(stage: &Stage, method: &str) {
    let failure = FakeFailure {
        message: Some("The answer didn't come back".to_owned()),
        ..FakeFailure::default()
    };
    stage.host.fail_next(method, Reason::Unreachable, failure);
}

fn not_known(whether: &str) -> String {
    format!(
        "Althar couldn't tell whether {whether}: The answer didn't come back. Read it with read_pull_request before you do it again."
    )
}

#[tokio::test]
async fn a_reply_whose_answer_was_lost_is_said_as_not_known_and_a_lead_s_goes_out_once() {
    let stage = hosted(FakeServiceOptions::of(Product::GitHub)).await;
    let reply = json!({ "body": "Up, as the bank does.", "pull_request": "#1" });
    let lead = "reply_on_pull_request (lead)";
    loses(&stage, "reply");
    let said = stage.calls(lead, reply.clone()).await.unwrap_err();
    assert_eq!(said, not_known("the reply went on PR #1"));
    // The same words again might be there twice, so they aren't sent.
    stage.calls(lead, reply.clone()).await.unwrap_err();
    assert_eq!(asked(&stage, "reply"), 1);

    loses(&stage, "reply");
    let coordinator = "reply_on_pull_request (coordinator)";
    let said = stage.calls(coordinator, reply).await.unwrap_err();
    assert_eq!(said, not_known("the reply went on PR #1"));
}

#[tokio::test]
async fn what_a_coordinator_does_whose_answer_was_lost_is_said_as_not_known() {
    let stage = hosted(FakeServiceOptions::of(Product::GitHub)).await;
    let one = json!({ "pull_request": "#1" });
    stage.host.fall_behind(1, &[]);
    loses(&stage, "updateBranch");
    let said = stage.calls("update_branch", one.clone()).await;
    let whether = "PR #1's branch was brought up to date";
    assert_eq!(said.unwrap_err(), not_known(whether));
    stage.host.draft_by_hand(1);
    loses(&stage, "markReady");
    let said = stage.calls("mark_ready", one.clone()).await;
    assert_eq!(said.unwrap_err(), not_known("PR #1 is ready now"));
    loses(&stage, "closeChange");
    let said = stage.calls("close_pull_request", one.clone()).await;
    assert_eq!(said.unwrap_err(), not_known("PR #1 is closed"));
    stage.host.close(1);
    loses(&stage, "reopenChange");
    let said = stage.calls("reopen_pull_request", one).await;
    assert_eq!(said.unwrap_err(), not_known("PR #1 is open again"));
}

#[tokio::test]
async fn checks_a_lead_runs_again_are_heard_so_where_the_answer_was_lost_too() {
    let stage = Stage::new().await;
    stage.host.set_checks(1, &[check(CheckState::Failed)]);
    loses(&stage, "rerun");
    let said = stage.calls("rerun_check (lead)", json!({})).await.unwrap();
    assert_eq!(
        said,
        "Althar couldn't tell whether test runs again: The answer didn't come back. Read it with read_checks before you ask for it again."
    );
    let kept = "SELECT count(*) FROM observations WHERE kind = 'checks_rerun' AND payload ->> '$.by' = 'lead'";
    assert_eq!(stage.one::<i64>(kept), 1);
    // One its host refuses isn't run again, and nothing is kept of it.
    let refused = FakeFailure::default();
    stage.host.fail_next("rerun", Reason::Forbidden, refused);
    let said = stage.calls("rerun_check (lead)", json!({})).await.unwrap();
    assert!(
        said.starts_with("GitHub refused to run test again"),
        "{said}"
    );
    assert_eq!(stage.one::<i64>(kept), 1);
    let asking = "SELECT count(*) FROM observations WHERE kind = 'checks_rerun_asked'";
    assert_eq!(stage.one::<i64>(asking), 0);
}

#[tokio::test]
async fn a_lead_that_names_none_of_its_task_s_replies_on_none() {
    let stage = Stage::new().await;
    let reply = json!({ "body": "Yes.", "pull_request": "web#3" });
    let said = stage.calls("reply_on_pull_request (lead)", reply).await;
    assert_eq!(
        said.unwrap_err(),
        "This task's pull request is PR #1. Leave pull_request out for it, or name another of the project's by its link or number."
    );
    assert_eq!(asked(&stage, "reply"), 0);
}

#[tokio::test]
async fn one_whose_closing_is_final_is_closed_on_the_person_s_word_alone() {
    let stage = hosted(FakeServiceOptions::of(Product::BitbucketCloud)).await;
    let own = format!(
        "UPDATE external_links SET snapshot = json_set(snapshot, '$.own', 1) WHERE id = '{LINK}'"
    );
    stage.run(&own);
    let said = stage
        .calls("close_pull_request", json!({ "pull_request": "#1" }))
        .await
        .unwrap_err();
    assert!(said.contains("is final"), "{said}");
    assert_eq!(asked(&stage, "closeChange"), 0);
}

#[tokio::test]
async fn a_build_that_is_another_service_s_is_said_with_its_page() {
    let stage = Stage::on(FakeServiceOptions {
        reruns: false,
        ..FakeServiceOptions::of(Product::GitHub)
    })
    .await;
    let failed = FakeCheck {
        url: Some("https://ci.example/7".to_owned()),
        ..check(CheckState::Failed)
    };
    stage.host.set_checks(1, &[failed]);
    let said = stage.calls("rerun_check (lead)", json!({})).await.unwrap();
    assert!(said.starts_with("test can't be run again here: "), "{said}");
    assert!(said.ends_with("https://ci.example/7"), "{said}");
}

#[tokio::test]
async fn a_lead_reads_the_rest_of_its_task_s_pull_requests_where_one_can_t_be() {
    let stage = Stage::new().await;
    // What is kept of its connection can't be read, which is neither the host's word nor the person's to put right.
    stage.run(&format!(
        r#"INSERT INTO connections (id, device_id, product, web_url, api_url, account_id, account_login, auth, credential_ref,
               state, created_at, updated_at)
             SELECT 'conn_00000000000000000000000000000002', device_id, product, web_url, CAST(X'ff' AS TEXT),
               '2', account_login, auth, 'none', state, created_at, updated_at FROM connections;
           INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, snapshot,
               listening, created_at, updated_at, state)
             SELECT 'xlink_00000000000000000000000000000002', project_id, task_id, 'conn_00000000000000000000000000000002', product,
               kind, 'another', 'meridian/web#7', '#7', 'https://else.example/7',
               json_set(snapshot, '$.number', 7, '$.url', 'https://else.example/7', '$.repository', json('["meridian","web"]')),
               1, '2026-11-02T09:00:00.000Z', '2026-11-02T09:00:00.000Z', state FROM external_links WHERE id = '{LINK}';"#
    ));
    let read = stage
        .calls("read_pull_request (lead)", json!({}))
        .await
        .unwrap();
    let (first, second) = read.split_once("\n\nweb#7: ").unwrap();
    assert!(
        first.starts_with("api#1: PR #1, \"Round up\" (open)"),
        "{first}"
    );
    assert_eq!(
        second,
        "Althar couldn’t read it (Althar could not do that, and what it did is in its log. Try again)."
    );
}
