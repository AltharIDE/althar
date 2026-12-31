//! What a release's steps come to where an answer was lost, or on a host that isn't GitHub: what the harness's scenarios
//! (packages/runtime-conformance/scenarios/releaseActs.ts) can't hold to the TypeScript's. The same as packages/runtime/tests/
//! workflow/pullRequests/coordinatorReleases.test.ts, but that an answer lost is said as not known, and looked for before
//! anything goes again.

use std::fs;
use std::path::PathBuf;

use althar_connectors::errors::Reason;
use althar_connectors::model::{CheckState, Product};
use althar_connectors::testing::{FakeFailure, FakeGate, FakeRun, FakeServiceOptions};
use serde_json::{Value, json};

use crate::pull_tools::{asked, hosted, loses};
use crate::stage::{DEVICE, Stage};

const PATH: [&str; 2] = ["meridian", "api"];
const COMMIT: &str = "5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e";
const TAG: &str = "v0.7.0";
const PUSH: &str = "push_tag (coordinator)";

/// A project on a host of `product`'s, whose person said to release it.
async fn on(product: Product) -> Stage {
    let stage = hosted(FakeServiceOptions::of(product)).await;
    stage.word();
    stage
}

fn waits_on(name: &str, gate: &str) -> FakeRun {
    FakeRun {
        reference: TAG.to_owned(),
        name: Some(name.to_owned()),
        state: Some(CheckState::Queued),
        gates: vec![FakeGate {
            name: gate.to_owned(),
            kind: None,
            approvable: true,
        }],
    }
}

/// What a tool says, which holds `words`.
async fn does(stage: &Stage, tool: &str, input: Value, words: &str) {
    let said = stage.asks(tool, input).await.unwrap();
    assert!(said.contains(words), "{words:?} isn't in {said:?}");
}

/// Why it doesn't, which holds `words`.
async fn refuses(stage: &Stage, tool: &str, input: Value, words: &str) {
    let said = stage.asks(tool, input).await.unwrap_err();
    assert!(said.contains(words), "{words:?} isn't in {said:?}");
}

#[tokio::test]
async fn a_tag_whose_answer_was_lost_is_looked_for_before_it_goes_again() {
    let stage = on(Product::GitHub).await;
    let tag = json!({ "tag": TAG, "commit": COMMIT });
    loses(&stage, "pushTag");
    refuses(
        &stage,
        PUSH,
        tag.clone(),
        "The action’s answer is uncertain",
    )
    .await;
    // It landed after all: read so, it isn't pushed again.
    stage.host.tag_by_hand(&PATH, TAG, COMMIT);
    does(&stage, PUSH, tag.clone(), "is on 5ca1ab1e already").await;
    assert_eq!(asked(&stage, "pushTag"), 1);
    // Another's answer lost, and it didn't: read as not there, it goes once more.
    let next = json!({ "tag": "v0.7.1", "commit": COMMIT });
    loses(&stage, "pushTag");
    refuses(&stage, PUSH, next.clone(), "is uncertain").await;
    does(
        &stage,
        PUSH,
        next,
        "Pushed the tag v0.7.1 on 5ca1ab1e on meridian/api",
    )
    .await;
    assert_eq!(asked(&stage, "pushTag"), 3);
}

#[tokio::test]
async fn a_tag_someone_deleted_is_pushed_again_on_the_same_word_and_one_refused_isn_t_there() {
    let stage = on(Product::GitHub).await;
    let tag = json!({ "tag": TAG, "commit": COMMIT });
    let deleted = json!({ "tag": TAG, "delete": true });
    does(&stage, PUSH, tag.clone(), "Pushed the tag").await;
    does(
        &stage,
        PUSH,
        deleted,
        "Deleted the tag v0.7.0 from meridian/api.",
    )
    .await;
    does(&stage, PUSH, tag, "Pushed the tag").await;
    assert_eq!(stage.host.tags_pushed().len(), 2);
    let failure = FakeFailure::default();
    stage.host.fail_next("pushTag", Reason::Forbidden, failure);
    let next = json!({ "tag": "v0.7.1", "commit": COMMIT });
    refuses(&stage, PUSH, next, "The code host said: ").await;
}

#[tokio::test]
async fn a_tag_moved_whose_host_refused_half_way_is_said_as_not_known() {
    let stage = on(Product::GitHub).await;
    stage.host.tag_by_hand(&PATH, TAG, &"1".repeat(40));
    let moves = json!({ "tag": TAG, "commit": COMMIT, "move": true });
    let failure = FakeFailure::default();
    stage.host.fail_next("pushTag", Reason::Rejected, failure);
    refuses(&stage, PUSH, moves.clone(), "is uncertain").await;
    does(&stage, PUSH, moves, "Moved the tag v0.7.0 to 5ca1ab1e").await;
}

#[tokio::test]
async fn an_approval_whose_answer_was_lost_is_given_once_where_nothing_waits_for_it_any_more() {
    let stage = on(Product::GitLab).await;
    stage.host.tag_by_hand(&PATH, TAG, COMMIT);
    let run = stage
        .host
        .start_run(&PATH, waits_on("deploy", "production"));
    let approves = json!({ "tag": TAG, "gate": "Production", "workflow": "Deploy" });
    loses(&stage, "approveRun");
    let tool = "approve_release_run";
    refuses(&stage, tool, approves.clone(), "is uncertain").await;
    // Waiting still, it wasn't given: it is, now.
    does(
        &stage,
        tool,
        approves.clone(),
        "Approved production for deploy on v0.7.0",
    )
    .await;
    assert_eq!(stage.host.approvals().len(), 1);
    // Another's, whose run went on past it.
    stage.host.finish_run(&run.id, CheckState::Passed);
    let next = stage.host.start_run(&PATH, waits_on("deploy", "staging"));
    let staging = json!({ "tag": TAG, "gate": "staging" });
    loses(&stage, "approveRun");
    refuses(&stage, tool, staging.clone(), "is uncertain").await;
    stage.host.finish_run(&next.id, CheckState::Running);
    does(&stage, tool, staging, "it was given, or its run ended").await;
    assert_eq!(stage.host.approvals().len(), 1);
}

#[tokio::test]
async fn gitlab_s_release_is_made_with_its_name_and_notes_once_its_tag_is_there() {
    let stage = on(Product::GitLab).await;
    let release = json!({ "tag": TAG, "name": "Seven", "notes": "It rounds." });
    let tool = "publish_release";
    refuses(&stage, tool, release.clone(), "push_tag makes it first").await;
    let files = json!({ "tag": TAG, "files": ["a.zip"] });
    refuses(&stage, tool, files, "publish without files").await;
    stage.host.tag_by_hand(&PATH, TAG, COMMIT);
    loses(&stage, "publishRelease");
    refuses(&stage, tool, release.clone(), "is uncertain").await;
    does(&stage, tool, release.clone(), "Published v0.7.0").await;
    does(&stage, tool, release, "v0.7.0 is released already").await;
    assert_eq!(stage.host.published(), [TAG]);
}

/// The project's repository, on this computer: a folder with `files`.
fn folder(stage: &Stage, files: &[&str]) -> PathBuf {
    let root = stage.home.root().join("api");
    fs::create_dir_all(&root).unwrap();
    for file in files {
        fs::write(root.join(file), file).unwrap();
    }
    let path = root.display();
    stage.run(&format!(
        "INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
           SELECT 'loc_00000000000000000000000000000001', project_id, id, '{DEVICE}', 'existing', '{path}', 'ready', created_at
             FROM repository_bindings"
    ));
    root
}

#[tokio::test]
async fn bitbucket_cloud_s_files_go_in_downloads_each_once_and_none_from_elsewhere() {
    let stage = on(Product::BitbucketCloud).await;
    let root = folder(&stage, &["api.zip", "api.dmg"]);
    let beside = stage.home.root().join("secret.txt");
    fs::write(&beside, "no").unwrap();
    let tool = "publish_release";
    stage.host.tag_by_hand(&PATH, TAG, COMMIT);
    let puts = |files: Value| json!({ "tag": TAG, "files": files });
    refuses(&stage, tool, json!({ "tag": TAG }), "name them (files)").await;
    let outside = "isn't a file in one of the project's repositories";
    let beside = beside.display().to_string();
    for path in ["../secret.txt", "nowhere.zip", ".", beside.as_str()] {
        refuses(&stage, tool, puts(json!([path])), outside).await;
    }
    // One of two refused, neither goes.
    refuses(
        &stage,
        tool,
        puts(json!(["api.zip", "nowhere.zip"])),
        outside,
    )
    .await;
    assert_eq!(asked(&stage, "publishRelease"), 0);
    does(
        &stage,
        tool,
        puts(json!(["api.zip"])),
        "Put api.zip in meridian/api's Downloads",
    )
    .await;
    // The one there already stays, and the rest goes beside it.
    let both = puts(json!(["api.zip", "api.dmg"]));
    does(&stage, tool, both.clone(), "for v0.7.0").await;
    does(
        &stage,
        tool,
        both,
        "Downloads holds api.zip, api.dmg already.",
    )
    .await;
    // One named by a link inside is found there by the name it was asked for by.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("api.zip"), root.join("latest.zip")).unwrap();
        let latest = puts(json!(["latest.zip"]));
        does(&stage, tool, latest.clone(), "Put latest.zip").await;
        does(&stage, tool, latest, "holds latest.zip already").await;
    }
    drop(root);
}

#[tokio::test]
async fn a_bitbucket_s_steps_are_its_person_s_and_data_center_s_tag_is_its_release() {
    let cloud = on(Product::BitbucketCloud).await;
    cloud.host.tag_by_hand(&PATH, TAG, COMMIT);
    cloud.host.start_run(&PATH, waits_on("release", "Deploy"));
    let tag = json!({ "tag": TAG });
    let tool = "approve_release_run";
    refuses(&cloud, tool, tag.clone(), "Bitbucket has no API to run one").await;
    assert!(cloud.host.approvals().is_empty());
    let center = on(Product::BitbucketDataCenter).await;
    center.host.tag_by_hand(&PATH, TAG, COMMIT);
    refuses(&center, "publish_release", tag, "the tag is the release").await;
}

#[tokio::test]
async fn a_pull_request_whose_opening_was_lost_is_looked_for_before_another_is_opened() {
    let stage = on(Product::GitHub).await;
    stage.host.move_branch(&PATH, "release/0.7.0", COMMIT);
    let opens = json!({ "from": "release/0.7.0", "title": "Release 0.7.0" });
    let tool = "open_pull_request";
    loses(&stage, "openChange");
    refuses(&stage, tool, opens.clone(), "is uncertain").await;
    does(&stage, tool, opens.clone(), "PR #2").await;
    does(&stage, tool, opens, "PR #2").await;
    assert_eq!(asked(&stage, "openChange"), 2);
}
