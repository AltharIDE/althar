//! A pull request merges only into the branch its work is to go into: one stacked on another never into that one's branch once
//! it merged or closed, whatever kept it from being pointed on. And a merge whose answer was lost, or that never landed, can be
//! pressed again.

use althar_connectors::errors::Reason;
use althar_connectors::model::LeftQueue;
use althar_connectors::testing::{FakeFailure, MergedHow};
use althar_kit::errors::{ErrorCode, MergeRefusal};
use althar_rt_workflow::changes::merging::LANDING_EVERY;
use althar_rt_workflow::failed::Failed;

use crate::merged::stacked;
use crate::merging::{code, is_moved, on_github, seen};
use crate::stage::{Stage, TASK, person};

const STATE: &str = "SELECT state FROM tasks";
const FIRST: &str =
    "SELECT (snapshot ->> '$.state') || ' ' || listening FROM external_links WHERE key = '#1'";

/// A stack of two, both looked at.
async fn stack() -> Stage {
    let stage = stacked().await;
    stage.look().await;
    stage
}

/// Which goes where, and where to.
fn astray(failed: Failed) -> (Option<String>, String, Option<String>) {
    match code(failed) {
        ErrorCode::CantMerge {
            why: MergeRefusal::Astray,
            into,
            detail,
            change,
            ..
        } => (change, detail, into),
        other => panic!("another refusal: {other:?}"),
    }
}

fn into_the_one_below() -> (Option<String>, String, Option<String>) {
    let (name, into) = ("PR #2".to_owned(), "main".to_owned());
    (Some(name), "althar/round-up".to_owned(), Some(into))
}

const ONE: (u64, MergedHow) = (1, MergedHow::Merge);
const TWO: (u64, MergedHow) = (2, MergedHow::Merge);

#[tokio::test]
async fn one_its_host_would_not_point_on_is_not_merged_into_the_branch_below_that_merged() {
    let stage = stack().await;
    let no = FakeFailure::default();
    (stage.host).fail_next("editChange", Reason::Forbidden, no);
    let refused = stage.merge_at(&seen("b"), 2, false).await.unwrap_err();
    assert_eq!(astray(refused), into_the_one_below());
    assert_eq!(stage.merges(), [ONE]);
    assert_eq!(stage.one::<String>(STATE), "open");
    // Pointed on by hand and looked at again, it merges.
    stage.host.point_by_hand(2, "main");
    stage.look().await;
    stage.merge_at(&seen("b"), 2, false).await.unwrap();
    assert_eq!(stage.merges(), [ONE, TWO]);
    assert_eq!(stage.one::<String>(STATE), "done");
}

#[tokio::test]
async fn nor_one_listened_to_no_more_nor_one_whose_below_was_closed() {
    let stage = stack().await;
    stage.run("UPDATE external_links SET listening = 0 WHERE key = '#2'");
    let refused = stage.merge_at(&seen("b"), 2, false).await.unwrap_err();
    assert_eq!(astray(refused), into_the_one_below());
    assert_eq!(stage.merges(), [ONE]);

    let stage = stack().await;
    stage.host.close(1);
    stage.look().await;
    let refused = stage.merge_at(&seen("b"), 2, false).await.unwrap_err();
    assert_eq!(astray(refused), into_the_one_below());
    assert_eq!(stage.merges(), []);
}

#[tokio::test]
async fn one_its_host_has_going_elsewhere_than_they_saw_is_looked_at_again_first() {
    let stage = on_github().await;
    stage.look().await;
    stage.host.point_by_hand(1, "release");
    assert!(is_moved(stage.merge().await.unwrap_err()));
    assert_eq!(stage.merges(), []);
    // Seen there, it is their own choice.
    stage.merge().await.unwrap();
    assert_eq!(stage.merges(), [ONE]);
}

#[tokio::test]
async fn its_task_is_not_done_by_one_merged_into_a_branch_that_merged_before_it() {
    let stage = stack().await;
    let no = FakeFailure::default();
    (stage.host).fail_next("editChange", Reason::Forbidden, no);
    stage.host.merge_by_hand(1);
    stage.look().await;
    stage.host.merge_by_hand(2);
    stage.look().await;
    assert_eq!(stage.one::<String>(STATE), "open");
    let not_done = "Not done yet: PR #2 went into althar/round-up, not main.";
    assert!(stage.lines().iter().any(|line| line == not_done));

    // Merged into it before it merged itself, it went in with it.
    let stage = stack().await;
    stage.host.merge_by_hand(2);
    stage.look().await;
    assert_eq!(stage.one::<String>(STATE), "open");
    stage.host.merge_by_hand(1);
    stage.look().await;
    assert_eq!(stage.one::<String>(STATE), "done");
}

#[tokio::test]
async fn one_whose_host_could_not_be_asked_is_pointed_on_by_the_look_after_the_merge() {
    let stage = stack().await;
    let unread = FakeFailure::default();
    (stage.host).fail_next("editChange", Reason::Unreachable, unread);
    stage.merge().await.unwrap();
    assert_eq!(stage.one::<String>(FIRST), "merged 0");
    assert_eq!(stage.host.change_of(2).unwrap().target, "main");
    let lines = stage.lines();
    let said = lines
        .iter()
        .filter(|line| line.contains("goes into main now"));
    assert_eq!(said.count(), 1);
    assert!(!lines.iter().any(|line| line.contains("point it at")));
}

#[tokio::test]
async fn one_that_never_got_to_its_host_is_merged_at_the_next_press() {
    let stage = on_github().await;
    let undone = FakeFailure {
        undone: true,
        ..FakeFailure::default()
    };
    (stage.host).fail_next("merge", Reason::Unreachable, undone);
    assert!(matches!(stage.merge().await.unwrap_err(), Failed::Host(_)));
    stage.merge().await.unwrap();
    assert_eq!(stage.merges(), [ONE]);
}

#[tokio::test]
async fn one_lost_or_not_landed_is_sent_again_a_while_after() {
    let stage = on_github().await;
    let lost = FakeFailure::default();
    (stage.host).fail_next("merge", Reason::Unreachable, lost);
    stage.merge().await.unwrap_err();
    let soon = code(stage.merge().await.unwrap_err());
    assert!(matches!(soon, ErrorCode::OutwardUncertain));
    stage.home.clock.advance(LANDING_EVERY * 31).await;
    // Taken, and never landed: what waits for it to land isn't waited for here.
    stage.host.land_later();
    let url = stage.host.change_of(1).unwrap().url;
    let press = || {
        let seen = (seen("a"), Some(url.clone()));
        (stage.changes).merge(person(), TASK.to_owned(), seen, false)
    };
    press().await.unwrap();
    press().await.unwrap();
    assert_eq!(stage.merges(), [ONE]);
    stage.home.clock.advance(LANDING_EVERY * 31).await;
    press().await.unwrap();
    assert_eq!(stage.merges(), [ONE, ONE]);
    stage.host.merge_by_hand(1);
    stage.home.clock.advance(LANDING_EVERY).await;
    stage.home.background.settled().await;
    assert_eq!(stage.one::<String>(STATE), "done");
}

#[tokio::test]
async fn one_its_queue_sent_back_is_out_of_it_with_nobody_to_tell_and_its_lead_told_once_after() {
    let stage = on_github().await;
    stage.look().await;
    stage.host.merge_queue();
    stage.merge().await.unwrap();
    *stage.lead.hears.lock().unwrap() = false;
    stage.host.dequeue(1, LeftQueue::Conflict);
    stage.look().await;
    let queued = "SELECT snapshot ->> '$.queued' FROM external_links";
    let left = "SELECT snapshot ->> '$.leftQueue' FROM external_links";
    assert_eq!(stage.one::<Option<i64>>(queued), None);
    assert_eq!(stage.one::<i64>(left), 1);
    let taken = || {
        let lines = stage.lines().into_iter();
        lines
            .filter(|line| {
                line.contains("took PR #1 out") || line.contains("out of the merge queue")
            })
            .count()
    };
    assert_eq!(taken(), 1, "{:?}", stage.lines());
    stage.look().await;
    assert_eq!(stage.lead.told.lock().unwrap().len(), 0);
    *stage.lead.hears.lock().unwrap() = true;
    stage.look().await;
    stage.look().await;
    assert_eq!(stage.lead.told.lock().unwrap().len(), 1);
    assert_eq!(taken(), 1);
}
