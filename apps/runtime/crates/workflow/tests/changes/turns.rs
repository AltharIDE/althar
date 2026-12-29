//! The turns of listening: a task that asks is asked about at once, and takes none of the others' time.

use althar_connectors::errors::Reason;
use althar_connectors::testing::{FakeFailure, FakePullRequest};

use crate::merged::id;
use crate::stage::Stage;

const AT: &str = "2026-11-02T08:00:00.000Z";

/// Another task's pull request, #2, listened to beside the first's.
async fn two() -> Stage {
    let stage = Stage::new().await;
    let other = stage.host.add_pull_request(FakePullRequest {
        path: vec!["meridian".to_owned(), "api".to_owned()],
        title: "Send receipts".to_owned(),
        author: "you".to_owned(),
        source: Some("althar/receipts".to_owned()),
        head_sha: Some("b".repeat(40)),
        ..FakePullRequest::default()
    });
    stage.run(&format!(
        "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
           SELECT '{task}', project_id, 'Receipts', 'receipts', 'open', created_by_actor_id, '{AT}' FROM tasks;
         INSERT INTO threads (id, project_id, kind, task_id, created_at)
           SELECT '{thread}', project_id, 'task', '{task}', '{AT}' FROM threads;
         INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, snapshot,
             listening, cursor, created_at, updated_at, state)
           SELECT '{link}', project_id, '{task}', connection_id, product, kind, '{external}', 'meridian/api#2', '#2', '{url}',
             json_set(snapshot, '$.number', 2, '$.url', '{url}', '$.headSha', '{head}'), 1, cursor, created_at, updated_at, 'open'
             FROM external_links;",
        task = id("task", 2),
        thread = id("thr", 2),
        link = id("xlink", 2),
        external = other.id,
        url = other.url,
        head = "b".repeat(40),
    ));
    stage
}

const OTHER_ASKED: &str = "SELECT polled_at FROM external_links WHERE key = '#2'";

fn asked(stage: &Stage) -> usize {
    let calls = stage.host.calls();
    calls.iter().filter(|call| *call == "change").count()
}

#[tokio::test]
async fn tasks_opened_one_after_another_don_t_keep_the_others_from_being_asked_about() {
    let stage = two().await;
    for _ in 0..4 {
        stage.look().await;
        assert_eq!(stage.one::<Option<String>>(OTHER_ASKED), None);
        stage.later(9).await;
    }
    assert!(stage.one::<Option<String>>(OTHER_ASKED).is_some());
}

#[tokio::test]
async fn a_task_that_asks_is_asked_about_after_a_failure_and_not_before_a_rate_limit_ends() {
    let stage = Stage::new().await;
    stage.look().await;
    (stage.host).fail_next("change", Reason::Unreachable, FakeFailure::default());
    stage.look().await;
    let before = asked(&stage);
    stage.look().await;
    assert_eq!(asked(&stage), before + 1);

    let failure = FakeFailure {
        retry_at: Some("2026-11-02T09:10:00.000Z".to_owned()),
        ..FakeFailure::default()
    };
    (stage.host).fail_next("change", Reason::RateLimited, failure);
    stage.look().await;
    let before = asked(&stage);
    stage.looks(3).await;
    assert_eq!(asked(&stage), before);
    stage.later(10 * 60).await;
    stage.look().await;
    assert!(asked(&stage) > before);
}

#[tokio::test]
async fn a_look_that_panics_ends_neither_its_turn_nor_the_listening() {
    let stage = two().await;
    *stage.lead.panics.lock().unwrap() = true;
    stage.turn().await;
    assert!(stage.one::<Option<String>>(OTHER_ASKED).is_some());
    let polled = "SELECT polled_at FROM external_links WHERE key = '#1'";
    assert_eq!(stage.one::<Option<String>>(polled), None);
    stage.look().await;
    assert!(stage.one::<Option<String>>(polled).is_some());
}
