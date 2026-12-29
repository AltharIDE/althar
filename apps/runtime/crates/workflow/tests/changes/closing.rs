//! A task's pull request marked ready and closed on its host as the person says, once, and what its host has after kept.

use althar_connectors::errors::Reason;
use althar_connectors::model::Product;
use althar_connectors::testing::{FakeFailure, FakeServiceOptions};
use althar_rt_workflow::failed::Failed;

use crate::stage::{Stage, TASK, person};

const SEEN: &str = "SELECT (snapshot ->> '$.state') || ' ' || listening FROM external_links";

async fn close(stage: &Stage, delete_branch: bool) -> Result<Option<String>, Failed> {
    let url: String = stage.one("SELECT url FROM external_links");
    let changes = &stage.changes;
    changes
        .close(person(), TASK.to_owned(), url, delete_branch)
        .await
}

fn asked(stage: &Stage, method: &str) -> usize {
    let calls = stage.host.calls();
    calls.iter().filter(|call| *call == method).count()
}

#[tokio::test]
async fn one_closed_is_said_and_listened_to_no_more_and_its_branch_goes_where_asked() {
    let stage = Stage::on(FakeServiceOptions::of(Product::GitHub)).await;
    assert_eq!(close(&stage, true).await.unwrap(), None);
    assert_eq!(stage.one::<String>(SEEN), "closed 0");
    assert_eq!(stage.host.branches_deleted(), [1]);
    let arrivals = "SELECT count(*) FROM thread_items WHERE content ->> '$.kind' = 'closed'";
    assert_eq!(stage.one::<i64>(arrivals), 1);

    // Closed already, it isn't closed again, nor its branch deleted.
    assert_eq!(close(&stage, true).await.unwrap(), None);
    assert_eq!(asked(&stage, "closeChange"), 1);
    assert_eq!(stage.host.branches_deleted(), [1]);
    assert_eq!(stage.one::<i64>(arrivals), 1);

    // Opened again, it can be.
    stage.host.reopen(1);
    close(&stage, false).await.unwrap();
    assert_eq!(asked(&stage, "closeChange"), 2);
}

#[tokio::test]
async fn one_that_merged_meanwhile_stays_merged_and_what_follows_it_is_done() {
    let stage = Stage::on(FakeServiceOptions::of(Product::GitHub)).await;
    stage.host.merge_by_hand(1);
    assert_eq!(close(&stage, true).await.unwrap(), None);
    assert_eq!(asked(&stage, "closeChange"), 0);
    assert!(stage.host.branches_deleted().is_empty());
    assert_eq!(stage.one::<String>(SEEN), "merged 0");
    let state = "SELECT state FROM tasks";
    assert_eq!(stage.one::<String>(state), "done", "{:?}", stage.lines());
}

#[tokio::test]
async fn a_branch_its_host_keeps_leaves_it_closed_and_says_why() {
    let stage = Stage::on(FakeServiceOptions::of(Product::GitHub)).await;
    let message = Some("The branch is protected.".to_owned());
    let failure = FakeFailure {
        message,
        ..FakeFailure::default()
    };
    stage
        .host
        .fail_next("deleteBranch", Reason::Forbidden, failure);
    let said = close(&stage, true).await.unwrap();
    assert_eq!(said.as_deref(), Some("The branch is protected."));
    assert_eq!(stage.one::<String>(SEEN), "closed 0");
}

#[tokio::test]
async fn a_draft_is_marked_ready_once_and_one_that_is_none_is_left() {
    let stage = Stage::on(FakeServiceOptions::of(Product::GitHub)).await;
    let ready = async || {
        stage
            .changes
            .mark_ready(person(), TASK.to_owned(), None)
            .await
    };
    let kept = || stage.one::<i64>("SELECT snapshot ->> '$.draft' FROM external_links");
    ready().await.unwrap();
    assert_eq!(asked(&stage, "markReady"), 0);
    // Put back in draft since, marking it again is another mark.
    for marks in [1, 2] {
        stage.host.draft_by_hand(1);
        stage.look().await;
        assert_eq!(kept(), 1);
        ready().await.unwrap();
        ready().await.unwrap();
        assert_eq!(asked(&stage, "markReady"), marks);
        assert!(!stage.host.changes()[0].draft);
        assert_eq!(kept(), 0);
    }
    // Ready there already, or closed, by the time it is asked: nothing is asked, and it is kept as it is there.
    stage.host.draft_by_hand(1);
    stage.look().await;
    stage.host.ready_by_hand(1);
    ready().await.unwrap();
    assert_eq!(kept(), 0);
    stage.host.draft_by_hand(1);
    stage.look().await;
    stage.host.close(1);
    ready().await.unwrap();
    assert_eq!(asked(&stage, "markReady"), 2);
    assert_eq!(stage.one::<String>(SEEN), "closed 0");
}
