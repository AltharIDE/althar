//! A task's pull request merged as the person says: once, at the head they saw, with nothing of its own left out unseen, and
//! heard whatever stopped Althar between its host and the record.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{ChangeState, LeftQueue, Product};
use althar_connectors::testing::{FakeFailure, FakeServiceOptions, MergedHow};
use althar_kit::errors::{ChangedSinceSeenWhat, ErrorCode, ShipRefusal};
use althar_rt_store::ActError;
use althar_rt_workflow::changes::merging::LANDING_EVERY;
use althar_rt_workflow::failed::Failed;

use crate::merged::stacked;
use crate::opening::Ready;
use crate::push_left::{by_lead, turn};
use crate::stage::{Stage, TASK, person};

const STATE: &str = "SELECT state FROM tasks";
const STOOD: &str = "SELECT (snapshot ->> '$.state') || ' ' || listening FROM external_links";
const QUEUED: &str = "SELECT snapshot ->> '$.queued' FROM external_links";
const MERGED: &str = "SELECT count(*) FROM thread_items WHERE content ->> '$.kind' = 'merged'";

pub fn seen(of: &str) -> String {
    of.repeat(40)
}

impl Stage {
    pub async fn merge_at(&self, head: &str, number: u64, without: bool) -> Result<(), Failed> {
        let url = self.host.change_of(number).unwrap().url;
        let changes = &self.changes;
        let merging = changes.merge(
            person(),
            TASK.to_owned(),
            (head.to_owned(), Some(url)),
            without,
        );
        let merged = merging.await;
        self.home.background.settled().await;
        merged
    }

    /// The person merges #1 at the head they saw.
    pub async fn merge(&self) -> Result<(), Failed> {
        self.merge_at(&seen("a"), 1, false).await
    }

    /// Its host's merges, in order: which, and how.
    pub fn merges(&self) -> Vec<(u64, MergedHow)> {
        let merged = self.host.merged().into_iter();
        merged.map(|one| (one.number, one.how)).collect()
    }

    fn times_asked(&self, method: &str) -> usize {
        let calls = self.host.calls();
        calls.iter().filter(|call| *call == method).count()
    }
}

pub fn code(failed: Failed) -> ErrorCode {
    match failed {
        Failed::Act(ActError::Refused(code)) => *code,
        other => panic!("another refusal: {other:?}"),
    }
}

pub fn is_moved(failed: Failed) -> bool {
    matches!(code(failed), ErrorCode::ChangedSinceSeen { what: None })
}

pub async fn on_github() -> Stage {
    Stage::on(FakeServiceOptions::of(Product::GitHub)).await
}

#[tokio::test]
async fn it_merges_at_the_head_they_saw_a_draft_marked_ready_first_and_never_twice() {
    let stage = on_github().await;
    stage.host.draft_by_hand(1);
    stage.look().await;
    // Its host says no: nothing changed, and it can be asked again.
    let no = FakeFailure::default();
    stage.host.fail_next("merge", Reason::Rejected, no);
    let refused = stage.merge().await.unwrap_err();
    assert!(matches!(
        refused,
        Failed::Host(ConnectorFailed {
            reason: Reason::Rejected,
            ..
        })
    ));
    // Its head moved while its host merged, and before.
    let moved = FakeFailure {
        status: Some(409),
        ..FakeFailure::default()
    };
    stage.host.fail_next("merge", Reason::Rejected, moved);
    assert!(is_moved(stage.merge().await.unwrap_err()));
    let tried = stage.times_asked("merge");
    assert!(is_moved(
        stage.merge_at(&seen("c"), 1, false).await.unwrap_err()
    ));
    assert_eq!(stage.times_asked("merge"), tried);
    assert_eq!(stage.one::<String>(STOOD), "open 1");

    stage.merge().await.unwrap();
    assert!(!stage.host.changes()[0].draft);
    assert_eq!(stage.times_asked("markReady"), 1);
    assert_eq!(stage.one::<String>(STOOD), "merged 0");
    assert_eq!(stage.one::<String>(STATE), "done");
    stage.merge().await.unwrap();
    assert_eq!(stage.merges(), [(1, MergedHow::Merge)]);
    assert_eq!(stage.one::<i64>(MERGED), 1);
}

#[tokio::test]
async fn it_is_settled_by_the_merges_own_answer_though_a_read_still_says_open() {
    let stage = on_github().await;
    stage.look().await;
    stage.host.lag_reads();
    stage.merge().await.unwrap();
    stage.later(60).await;
    assert_eq!(stage.one::<String>(STOOD), "merged 0");
    assert_eq!(stage.one::<String>(STATE), "done");
    assert_eq!(stage.one::<i64>(MERGED), 1);
}

#[tokio::test]
async fn one_its_host_took_but_has_not_landed_is_asked_about_soon_through_a_read_that_fails() {
    let stage = on_github().await;
    stage.host.land_later();
    let url = stage.host.change_of(1).unwrap().url;
    let changes = &stage.changes;
    let merging = changes.merge(person(), TASK.to_owned(), (seen("a"), Some(url)), false);
    merging.await.unwrap();
    assert_eq!(stage.one::<String>(STOOD), "open 1");
    let unread = FakeFailure::default();
    (stage.host).fail_next("change", Reason::Unreachable, unread);
    let step = async || {
        stage.home.clock.advance(LANDING_EVERY).await;
        for _ in 0..200 {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
    };
    step().await;
    assert_eq!(stage.one::<String>(STOOD), "open 1");
    stage.host.merge_by_hand(1);
    step().await;
    assert_eq!(stage.one::<String>(STOOD), "merged 0");
    assert_eq!(stage.one::<String>(STATE), "done");
    stage.lands().await;
    assert_eq!(stage.one::<i64>(MERGED), 1);
    assert_eq!(stage.merges(), [(1, MergedHow::Merge)]);
}

#[tokio::test]
async fn in_its_merge_queue_it_waits_is_said_once_and_is_merged_again_once_taken_out() {
    let stage = on_github().await;
    stage.look().await;
    stage.host.merge_queue();
    let said = || {
        let lines = stage.lines().into_iter();
        lines
            .filter(|line| line.contains("in the merge queue"))
            .count()
    };
    stage.merge().await.unwrap();
    assert_eq!(stage.one::<Option<i64>>(QUEUED), Some(1));
    assert_eq!(stage.one::<String>(STATE), "open");
    stage.merge().await.unwrap();
    assert_eq!((said(), stage.merges().len()), (1, 1));
    stage.host.dequeue(1, LeftQueue::Checks);
    stage.look().await;
    assert_eq!(stage.one::<Option<i64>>(QUEUED), None);
    // At the same head: another merge, not the first one's answer.
    stage.merge().await.unwrap();
    assert_eq!(stage.merges().len(), 2);
    stage.host.merge_by_hand(1);
    stage.look().await;
    assert_eq!(stage.one::<String>(STATE), "done");
}

#[tokio::test]
async fn it_goes_past_its_queue_only_where_its_host_lets_them_and_at_the_head_they_saw() {
    let allowed = Arc::new(AtomicBool::new(false));
    let may = allowed.clone();
    let stage = Stage::on(FakeServiceOptions {
        can_bypass_queue: Some(Arc::new(move || may.load(Ordering::SeqCst))),
        ..FakeServiceOptions::of(Product::GitHub)
    })
    .await;
    stage.host.merge_queue();
    stage.merge().await.unwrap();
    stage.merge_at(&seen("a"), 1, true).await.unwrap_err();
    assert_eq!(stage.one::<Option<i64>>(QUEUED), Some(1));
    allowed.store(true, Ordering::SeqCst);
    let unseen = stage.merge_at(&seen("c"), 1, true).await.unwrap_err();
    assert!(is_moved(unseen));
    stage.merge_at(&seen("a"), 1, true).await.unwrap();
    let merges = [(1, MergedHow::Queue), (1, MergedHow::Merge)];
    assert_eq!(stage.merges(), merges);
    assert_eq!(stage.one::<String>(STATE), "done");
}

#[tokio::test]
async fn stopped_after_its_host_merged_it_the_merge_is_heard_and_asked_once() {
    for table in ["UPDATE ON mutation_receipts", "UPDATE ON external_links"] {
        let mut stage = on_github().await;
        stage.look().await;
        stage.run(&format!(
            "CREATE TRIGGER stop BEFORE {table} BEGIN SELECT RAISE(ABORT, 'stopped here'); END;"
        ));
        stage.merge().await.unwrap_err();
        assert_eq!(stage.one::<String>(STOOD), "open 1");
        stage.run("DROP TRIGGER stop");
        stage.starts_again().await;
        stage.changes.reconcile().await;
        // The person presses it again, or Althar looks: either hears it merged.
        stage.merge().await.unwrap();
        assert_eq!(stage.one::<String>(STOOD), "merged 0", "{table}");
        assert_eq!(stage.one::<String>(STATE), "done");
        assert_eq!(stage.merges(), [(1, MergedHow::Merge)]);
        assert_eq!(stage.one::<i64>(MERGED), 1);
    }
}

#[tokio::test]
async fn one_whose_answer_was_lost_is_not_asked_again_at_that_head() {
    let stage = on_github().await;
    let lost = FakeFailure::default();
    (stage.host).fail_next("merge", Reason::Unreachable, lost);
    stage.merge().await.unwrap_err();
    let again = code(stage.merge().await.unwrap_err());
    assert!(matches!(again, ErrorCode::OutwardUncertain));
    assert_eq!(stage.times_asked("merge"), 1);
    // Merged on its host after all, it is heard.
    stage.host.merge_by_hand(1);
    stage.merge().await.unwrap();
    assert_eq!(stage.one::<String>(STATE), "done");
}

#[tokio::test]
async fn a_stack_merges_from_the_bottom_each_at_the_head_althar_showed() {
    let stage = stacked().await;
    stage.look().await;
    // Both drafts: each is marked ready itself.
    stage.host.draft_by_hand(1);
    stage.host.draft_by_hand(2);
    stage.look().await;
    stage.merge_at(&seen("b"), 2, false).await.unwrap();
    let merges = [(1, MergedHow::Merge), (2, MergedHow::Merge)];
    assert_eq!(stage.merges(), merges);
    assert_eq!(stage.host.change_of(2).unwrap().target, "main");
    assert_eq!(stage.one::<String>(STATE), "done", "{:?}", stage.lines());
}

#[tokio::test]
async fn one_above_waits_while_the_one_below_is_in_its_queue_and_neither_merges_past_what_was_seen()
{
    let stage = stacked().await;
    stage.look().await;
    // Someone pushed to the one below since Althar looked.
    stage.run(
        "UPDATE external_links SET snapshot = json_set(snapshot, '$.headSha', 'cccc') WHERE key = '#1'",
    );
    let moved = stage.merge_at(&seen("b"), 2, false).await.unwrap_err();
    assert!(is_moved(moved));
    assert!(stage.merges().is_empty());
    stage.look().await;
    stage.host.merge_queue();
    stage.merge_at(&seen("b"), 2, false).await.unwrap();
    assert_eq!(stage.merges(), [(1, MergedHow::Queue)]);
    let waits = "PR #2 merges once PR #1 below it has: press Merge again then.";
    assert!(stage.lines().iter().any(|line| line == waits));
    assert_eq!(stage.host.change_of(2).unwrap().state, ChangeState::Open);
}

#[tokio::test]
async fn once_its_card_said_why_what_its_lead_left_waits_a_merge_leaves_it_out() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    let went = on.there(crate::opening::BRANCH);
    turn(&on.stage);
    by_lead(&on.work, "c.txt", "three");
    let elsewhere = "b".repeat(40);
    on.stage.run(&format!(
        "UPDATE repository_changes SET head_commit = '{elsewhere}'"
    ));
    code(on.stage.merge_at(&went, 2, false).await.unwrap_err());
    on.stage.merge_at(&went, 2, false).await.unwrap();
    assert_eq!(on.stage.merges(), [(2, MergedHow::Merge)]);
}

#[tokio::test]
async fn commits_the_pull_request_has_not_are_never_left_out_unseen() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    let went = on.there(crate::opening::BRANCH);
    let merge = async || on.stage.merge_at(&went, 2, false).await;
    let changed = async || match code(merge().await.unwrap_err()) {
        ErrorCode::ChangedSinceSeen { what } => what,
        other => panic!("another refusal: {other:?}"),
    };
    // Someone else's on the pull request: what its lead left waits, and the person reads why before it merges without it.
    turn(&on.stage);
    let left = by_lead(&on.work, "c.txt", "three");
    let sent = "UPDATE repository_changes SET head_commit = ";
    on.stage.run(&format!("{sent}'{}'", "b".repeat(40)));
    assert_eq!(changed().await, Some(ChangedSinceSeenWhat::Branch));
    assert_eq!(on.there(crate::opening::BRANCH), went);
    // Althar's own again, what its lead left goes up: what they saw isn't what would merge.
    on.stage.run(&format!(
        "{sent}'{went}'; DELETE FROM observations WHERE kind = 'push_held'"
    ));
    assert_eq!(changed().await, None);
    assert_eq!(on.there(crate::opening::BRANCH), left);
    let went = left;
    let merge = async || on.stage.merge_at(&went, 2, false).await;
    // What the person committed by hand goes with Ship alone.
    on.commits("d.txt", "four");
    let held = code(merge().await.unwrap_err());
    let why = ShipRefusal::Held;
    assert!(matches!(held, ErrorCode::ShipRefused { why: said } if said == why));
    assert!(on.stage.merges().is_empty());
    // Held with nothing to send, it merges as they saw it.
    crate::waiting::git(&on.work, &["reset", "-q", "--hard", "HEAD~1"]);
    merge().await.unwrap();
    assert_eq!(on.stage.merges(), [(2, MergedHow::Merge)]);
}
