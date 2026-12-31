//! What is done outside Althar is done once: by its key, over an answer lost and a launch that ended as it was asked.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::Product;
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_rt_store::ActError;
use althar_rt_workflow::failed::Failed;
use althar_rt_workflow::outward::{Action, Again, Outside, Stands};

use crate::stage::Stage;
use crate::support::home::PROJECT;

const SYSTEM: &str = "act_00000000000000000000000000000002";

fn outside(stage: &Stage, launch: u32) -> Outside {
    Outside {
        ledger: stage.home.ledger.clone(),
        launch_id: format!("rt_{launch:032}"),
        system_id: SYSTEM.to_owned(),
    }
}

fn action(key: &str, retryable: bool) -> Action {
    Action {
        project_id: PROJECT.to_owned(),
        subject: ("task", "task_1".to_owned()),
        target: "linear:MER-1".to_owned(),
        operation: "comment",
        key: key.to_owned(),
        request: Json::Fields(vec![("body".to_owned(), Json::from("hi"))]),
        retryable,
        again: None,
    }
}

/// A call counted, answering as it is given.
async fn asked(
    calls: &AtomicU32,
    answer: Result<i64, (Reason, &str)>,
) -> Result<i64, ConnectorFailed> {
    calls.fetch_add(1, Ordering::Relaxed);
    answer.map_err(|(reason, words)| ConnectorFailed::new(Product::GitHub, reason, words))
}

fn is_uncertain(done: &Result<i64, Failed>) -> bool {
    matches!(done, Err(Failed::Act(ActError::Refused(code))) if **code == ErrorCode::OutwardUncertain)
}

/// How its latest receipt and work item stand, and what the work item says went wrong.
fn stands(stage: &Stage, key: &str) -> (String, String, Option<String>) {
    let of = |column: &str| {
        format!(
            "SELECT {column} FROM mutation_receipts m JOIN work_items w ON w.id = m.work_item_id
                WHERE m.idempotency_key = '{key}' ORDER BY m.rowid"
        )
    };
    (
        stage.one(&of("m.state")),
        stage.one(&of("w.state")),
        stage.one(&of("w.last_error")),
    )
}

fn said(receipt: &str, work: &str, error: Option<&str>) -> (String, String, Option<String>) {
    let error = error.map(str::to_owned);
    (receipt.to_owned(), work.to_owned(), error)
}

#[tokio::test]
async fn what_was_done_is_answered_again_without_asking_again() {
    let (stage, calls) = (Stage::new().await, AtomicU32::new(0));
    let outside = outside(&stage, 1);
    for answer in [7, 8] {
        let done = outside
            .act(
                action("done", false),
                None,
                |_| true,
                asked(&calls, Ok(answer)),
            )
            .await;
        assert_eq!(done.unwrap(), 7);
    }
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(stands(&stage, "done"), said("confirmed", "done", None));
}

#[tokio::test]
async fn what_its_service_refused_is_asked_again_and_what_it_said_is_kept_cut_short() {
    let (stage, calls) = (Stage::new().await, AtomicU32::new(0));
    let outside = outside(&stage, 1);
    let long = "x".repeat(800);
    let refused = asked(&calls, Err((Reason::Rejected, &long)));
    let done = outside
        .act(action("words", false), None, |_: &i64| true, refused)
        .await;
    assert!(matches!(done, Err(Failed::Host(_))));
    let kept = "x".repeat(500);
    assert_eq!(
        stands(&stage, "words"),
        said("failed", "failed", Some(&kept))
    );
    let again = asked(&calls, Ok(1));
    let done = outside
        .act(action("words", false), None, |_: &i64| true, again)
        .await;
    assert_eq!(done.unwrap(), 1);
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn an_answer_lost_isn_t_asked_again_unless_asking_again_can_t_do_it_twice() {
    let (stage, calls) = (Stage::new().await, AtomicU32::new(0));
    let outside = outside(&stage, 1);
    for (key, reason) in [
        ("merge", Reason::Unreachable),
        ("shape", Reason::InvalidResponse),
    ] {
        let lost = asked(&calls, Err((reason, "no answer")));
        let done = outside
            .act(action(key, false), None, |_: &i64| true, lost)
            .await;
        assert!(matches!(done, Err(Failed::Host(_))));
        let again = asked(&calls, Ok(1));
        let done = outside
            .act(action(key, false), None, |_: &i64| true, again)
            .await;
        assert!(is_uncertain(&done), "{key}");
    }
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    let again = asked(&calls, Ok(1));
    let done = outside
        .act(action("merge", true), None, |_: &i64| true, again)
        .await;
    assert_eq!(done.unwrap(), 1);
}

#[tokio::test]
async fn what_its_service_took_and_does_later_is_uncertain_until_it_is_read_back() {
    let (stage, calls) = (Stage::new().await, AtomicU32::new(0));
    let outside = outside(&stage, 1);
    let taken = asked(&calls, Ok(1));
    let done = outside
        .act(action("later", false), None, |_: &i64| false, taken)
        .await;
    assert_eq!(done.unwrap(), 1);
    assert_eq!(
        stands(&stage, "later"),
        said("uncertain", "uncertain", None)
    );
}

#[tokio::test]
async fn one_cut_short_as_it_was_asked_is_uncertain_to_this_launch_and_the_next() {
    let (stage, calls) = (Stage::new().await, AtomicU32::new(0));
    let first = outside(&stage, 1);
    let under_way = tokio::sync::Notify::new();
    let never = async {
        calls.fetch_add(1, Ordering::Relaxed);
        under_way.notify_one();
        std::future::pending::<Result<i64, ConnectorFailed>>().await
    };
    let act = first.act(action("merge", false), None, |_: &i64| true, never);
    tokio::select! {
        _ = act => panic!("it is never answered"),
        () = under_way.notified() => {}
    }
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(stands(&stage, "merge"), said("intended", "claimed", None));

    // Its own launch settles none of it, as it may be under way still, and asks none of it again.
    first.reconcile().await.unwrap();
    assert_eq!(stands(&stage, "merge"), said("intended", "claimed", None));
    let again = asked(&calls, Ok(1));
    let done = first
        .act(action("merge", false), None, |_: &i64| true, again)
        .await;
    assert!(is_uncertain(&done));

    let next = outside(&stage, 2);
    next.reconcile().await.unwrap();
    assert_eq!(
        stands(&stage, "merge"),
        said("uncertain", "uncertain", None)
    );
    let again = asked(&calls, Ok(1));
    let done = next
        .act(action("merge", false), None, |_: &i64| true, again)
        .await;
    assert!(is_uncertain(&done));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn what_it_was_wanted_for_no_longer_standing_leaves_it_undone_and_unrecorded() {
    let (stage, calls) = (Stage::new().await, AtomicU32::new(0));
    let changed: Stands = Box::new(|_| Err(ErrorCode::OutwardUncertain.into()));
    let done = outside(&stage, 1)
        .act(
            action("merge", false),
            Some(changed),
            |_: &i64| true,
            asked(&calls, Ok(1)),
        )
        .await;
    assert!(is_uncertain(&done));
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let receipts: i64 = stage.one("SELECT count(*) FROM mutation_receipts");
    let work: i64 = stage.one("SELECT count(*) FROM work_items");
    assert_eq!((receipts, work), (0, 0));
}

#[tokio::test]
async fn one_that_never_got_there_is_asked_again_at_once_and_one_whose_answer_is_not_known_a_while_after()
 {
    let (stage, calls) = (Stage::new().await, AtomicU32::new(0));
    let outside = outside(&stage, 1);
    let undone = async {
        calls.fetch_add(1, Ordering::Relaxed);
        let failed = ConnectorFailed::new(Product::GitHub, Reason::Unreachable, "Timed out");
        Err(failed.nothing_done())
    };
    let done = outside
        .act(action("read", false), None, |_: &i64| true, undone)
        .await;
    assert!(matches!(done, Err(Failed::Host(_))));
    let kept = said("failed", "failed", Some("Timed out"));
    assert_eq!(stands(&stage, "read"), kept);
    let done = outside
        .act(action("read", false), None, |_| true, asked(&calls, Ok(1)))
        .await;
    assert_eq!(done.unwrap(), 1);

    // One whose answer was lost, and one its service only said it would do: 5 is it done.
    let hour = Duration::from_secs(3_600);
    let done_again = |key: &str| Action {
        again: Some(Again {
            after: Some(hour),
            done: |kept| *kept == Json::from(5),
        }),
        ..action(key, false)
    };
    let lost = asked(&calls, Err((Reason::Unreachable, "Timed out")));
    let first = outside
        .act(done_again("lost"), None, |_: &i64| true, lost)
        .await;
    assert!(matches!(first, Err(Failed::Host(_))));
    let taken = asked(&calls, Ok(4));
    let first = outside
        .act(done_again("taken"), None, |_| true, taken)
        .await;
    assert_eq!(first.unwrap(), 4);
    stage
        .home
        .clock
        .advance(hour - Duration::from_secs(1))
        .await;
    let soon = asked(&calls, Ok(5));
    let soon = outside.act(done_again("lost"), None, |_| true, soon).await;
    assert!(is_uncertain(&soon));
    let soon = asked(&calls, Ok(5));
    let soon = outside.act(done_again("taken"), None, |_| true, soon).await;
    assert_eq!(soon.unwrap(), 4);
    assert_eq!(calls.load(Ordering::Relaxed), 4);
    stage.home.clock.advance(Duration::from_secs(2)).await;
    for key in ["lost", "taken", "lost", "taken"] {
        let later = asked(&calls, Ok(5));
        let later = outside.act(done_again(key), None, |_| true, later).await;
        assert_eq!(later.unwrap(), 5);
        // Done, it is asked no more, however long after.
        stage.home.clock.advance(hour * 2).await;
    }
    assert_eq!(calls.load(Ordering::Relaxed), 6);
}
