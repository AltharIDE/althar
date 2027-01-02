//! What is stacked on a task's pull request that merged is pointed where that went, once, where it still goes into its
//! branch and is Althar's to point.

use althar_connectors::errors::Reason;
use althar_connectors::model::{ChangeState, Product};
use althar_connectors::testing::{FakeFailure, FakePullRequest, FakeServiceOptions};

use crate::stage::{DEVICE, LINK, Stage, TASK};
use crate::support::home::PROJECT;

const AT: &str = "2026-11-02T08:00:00.000Z";
const TOWARD: &str = "SELECT toward FROM folders WHERE branch = 'althar/receipts'";
const EDITS: &str = "SELECT count(*) FROM mutation_receipts WHERE operation = 'edit_change'";

/// A stage whose task has two folders, the first the pull request's, the second as `second` says: its columns and values.
pub async fn stage(second: &str, path: &str) -> Stage {
    let stage = Stage::on(FakeServiceOptions::of(Product::GitHub)).await;
    let url: String = stage.one("SELECT url FROM external_links");
    stage.run(&format!(
        "UPDATE external_links SET snapshot = json_set(snapshot, '$.target', 'main');
         INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at, toward)
           VALUES ('{first}', '{PROJECT}', '{TASK}', '{binding}', '{DEVICE}', 'write', '/nowhere', 'main', 'althar/round-up', 'ready',
             '{AT}', NULL);
         INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at, {second});
         INSERT INTO repository_changes (id, project_id, change_set_id, binding_id, folder_id, branch, pull_request_url,
             pull_request_state, created_at, updated_at)
           VALUES ('{change}', '{PROJECT}', '{set}', '{binding}', '{first}', 'althar/round-up', '{url}', 'open', '{AT}', '{AT}');",
        second = second.replace(
            "VALUES (",
            &format!(
                "VALUES ('{}', '{PROJECT}', '{TASK}', '{}', '{DEVICE}', 'write', '{path}', 'main', 'althar/receipts', 'ready', '{AT}', ",
                id("ws", 2),
                id("repo", 1),
            ),
        ),
        first = id("ws", 1),
        binding = id("repo", 1),
        change = id("rchg", 1),
        set = id("cset", 1),
    ));
    stage
}

pub fn id(kind: &str, number: u32) -> String {
    format!("{kind}_{number:032}")
}

/// A stage with #2 open from the second folder, stacked on #1. Neither folder is on this computer, so git is asked nothing of
/// what was committed there.
pub async fn stacked() -> Stage {
    let stage = stage("toward) VALUES ('althar/round-up'", "/nowhere").await;
    let above = stage.host.add_pull_request(FakePullRequest {
        path: vec!["meridian".to_owned(), "api".to_owned()],
        title: "Send receipts".to_owned(),
        author: "you".to_owned(),
        source: Some("althar/receipts".to_owned()),
        target: Some("althar/round-up".to_owned()),
        head_sha: Some("b".repeat(40)),
        ..FakePullRequest::default()
    });
    stage.run(&format!(
        "INSERT INTO repository_bindings (id, project_id, slug, role, display_name, default_base_ref, created_at)
           VALUES ('{repository}', '{PROJECT}', 'api', 'primary', 'api', 'origin/main', '{AT}');
         UPDATE folders SET access = 'read';
         INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, snapshot,
             listening, cursor, created_at, updated_at, state)
           SELECT '{second}', project_id, task_id, connection_id, product, kind, '{external}', 'meridian/api#2', '#2', '{url}',
             json_set(snapshot, '$.number', 2, '$.url', '{url}', '$.target', 'althar/round-up', '$.headSha', '{head}'),
             1, cursor, created_at, updated_at, 'open' FROM external_links;
         INSERT INTO repository_changes (id, project_id, change_set_id, binding_id, folder_id, branch, pull_request_url,
             pull_request_state, created_at, updated_at)
           VALUES ('{change}', '{PROJECT}', '{set}', '{binding}', '{folder}', 'althar/receipts', '{url}', 'open', '{AT}', '{AT}');",
        second = id("xlink", 2),
        external = above.id,
        url = above.url,
        head = "b".repeat(40),
        change = id("rchg", 2),
        set = id("cset", 1),
        repository = id("repo", 1),
        binding = id("repo", 2),
        folder = id("ws", 2),
    ));
    stage
}

const SAID: &str = "PR #2 goes into main now, as PR #1 merged.";

fn target(stage: &Stage) -> String {
    stage.host.change_of(2).unwrap().target
}

#[tokio::test]
async fn a_pull_request_stacked_on_one_merged_is_pointed_where_it_went_once() {
    let stage = stacked().await;
    stage.look().await;
    stage.host.merge_by_hand(1);
    stage.look().await;
    let pointed = |stage: &Stage| {
        let now = stage.host.change_of(2).unwrap();
        assert_eq!(
            (now.target.as_str(), now.state),
            ("main", ChangeState::Open)
        );
        assert_eq!(stage.one::<Option<String>>(TOWARD), None);
        assert_eq!(stage.one::<i64>(EDITS), 1);
        let target = "SELECT snapshot ->> '$.target' FROM external_links WHERE key = '#2'";
        assert_eq!(stage.one::<String>(target), "main");
    };
    pointed(&stage);
    assert!(stage.lines().iter().any(|line| line == SAID));
    assert_eq!(stage.one::<String>("SELECT state FROM tasks"), "open");

    // As it stood had Althar stopped once its host was asked, before it wrote so.
    stage.run(&format!(
        "UPDATE folders SET toward = 'althar/round-up' WHERE branch = 'althar/receipts';
         UPDATE external_links SET snapshot = json_set(snapshot, '$.target', 'althar/round-up') WHERE key = '#2';
         UPDATE external_links SET listening = 1, polled_at = NULL WHERE id = '{LINK}';"
    ));
    stage.look().await;
    pointed(&stage);
}

#[tokio::test]
async fn one_pointed_elsewhere_since_or_listened_to_no_more_is_left_where_it_is() {
    let stage = stacked().await;
    stage.looks(2).await;
    stage.host.point_by_hand(2, "release");
    stage.host.merge_by_hand(1);
    stage.look().await;
    assert_eq!(target(&stage), "release");
    assert_eq!(stage.one::<Option<String>>(TOWARD), None);

    let stopped = stacked().await;
    stopped.look().await;
    stopped.run("UPDATE external_links SET listening = 0 WHERE key = '#2'");
    stopped.host.merge_by_hand(1);
    stopped.look().await;
    assert_eq!(target(&stopped), "althar/round-up");

    let closed = stacked().await;
    closed.look().await;
    closed.host.close(2);
    closed.host.merge_by_hand(1);
    closed.look().await;
    assert_eq!(target(&closed), "althar/round-up");

    for stage in [stage, stopped, closed] {
        assert_eq!(stage.one::<i64>(EDITS), 0);
        assert!(!stage.lines().iter().any(|line| line.contains("PR #2 goes")));
        assert!(!stage.lines().iter().any(|line| line.contains("stacked")));
    }
}

#[tokio::test]
async fn a_host_that_can_t_be_asked_now_is_asked_again_and_its_refusal_is_said() {
    let listening = format!("SELECT listening FROM external_links WHERE id = '{LINK}'");
    let refused = "PR #1 merged, but the pull request stacked on it still goes into althar/round-up: point it at main on its host.";
    for reason in [Reason::RateLimited, Reason::Unreachable] {
        let stage = stacked().await;
        stage.looks(2).await;
        (stage.host).fail_next("editChange", reason, FakeFailure::default());
        stage.host.merge_by_hand(1);
        stage.look().await;
        assert_eq!(target(&stage), "althar/round-up", "{reason:?}");
        assert_eq!(stage.one::<i64>(&listening), 1, "{reason:?}");
        assert!(!stage.lines().iter().any(|line| line == refused));
        // As long as one that couldn't be asked waits.
        stage.later(150).await;
        stage.look().await;
        assert_eq!(target(&stage), "main", "{reason:?}");
        assert_eq!(stage.one::<i64>(&listening), 0, "{reason:?}");
        assert_eq!(stage.lines().iter().filter(|line| *line == SAID).count(), 1);
    }

    let stage = stacked().await;
    stage.looks(2).await;
    (stage.host).fail_next("editChange", Reason::Rejected, FakeFailure::default());
    stage.host.merge_by_hand(1);
    stage.look().await;
    assert_eq!(target(&stage), "althar/round-up");
    assert_eq!(stage.one::<i64>(&listening), 0);
    assert!(stage.lines().iter().any(|line| line == refused));
}
