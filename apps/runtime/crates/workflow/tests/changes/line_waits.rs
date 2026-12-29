//! What the merge line waits for before it merges, and how it lets go of one that won't: every check reported at the head, a lost
//! answer that can land no more, and its host's own queue emptied of it before it is said not merged
//! (packages/runtime/tests/coordinator/mergeWhenGreen.test.ts).

use std::sync::Arc;

use althar_connectors::errors::Reason;
use althar_connectors::model::{CheckState, MergeRules, RequiredChecks};
use althar_connectors::testing::{FakeFailure, FakeServiceOptions, MergedHow};
use serde_json::json;

use crate::line::{Held, Lined, back, github, waits};
use crate::merging::seen;

/// How often a call was made of the host.
fn asked(on: &Lined, method: &str) -> usize {
    let calls = on.stage.host.calls();
    calls.iter().filter(|call| *call == method).count()
}

#[tokio::test]
async fn a_merge_whose_answer_was_lost_is_asked_for_once_more_when_it_can_t_land_any_more_then_ends()
 {
    let mut on = Lined::new().await;
    on.checks_are(CheckState::Passed);
    let lose = |on: &Lined| {
        let lost = FakeFailure::default();
        on.stage.host.fail_next("merge", Reason::Unreachable, lost);
    };
    lose(&on);
    on.press("one").await;
    on.stage.starts_again().await;
    on.stage.line.begin();
    for _ in 0..3 {
        on.sweep().await;
    }
    assert_eq!(asked(&on, "merge"), 1);
    lose(&on);
    on.stage.later(10 * 60).await;
    on.sweep().await;
    on.sweep().await;
    assert_eq!(asked(&on, "merge"), 2);
    assert_eq!(on.shown().await, waits("one"));
    on.stage.later(10 * 60).await;
    on.sweep().await;
    on.sweep().await;
    assert_eq!(asked(&on, "merge"), 2);
    let ended = on.shown().await["reason"].to_string();
    assert!(ended.contains("was asked twice to merge"), "{ended}");
    // Pressed again, it is asked for once the last can no longer land.
    on.press("two").await;
    on.sweep().await;
    assert_eq!(on.merged(), [(1, MergedHow::Merge)]);
}

#[tokio::test]
async fn a_merge_its_host_can_t_take_now_waits_for_the_next_sweep() {
    let on = Lined::new().await;
    on.checks_are(CheckState::Passed);
    let busy = FakeFailure::default();
    on.stage.host.fail_next("merge", Reason::RateLimited, busy);
    // Read at once as it is pressed.
    on.press("one").await;
    assert_eq!(asked(&on, "merge"), 1);
    assert_eq!(on.merged(), []);
    on.sweep().await;
    assert_eq!(on.merged(), [(1, MergedHow::Merge)]);
}

#[tokio::test]
async fn one_to_step_out_of_line_is_taken_out_of_its_host_s_queue_before_it_is_said_not_merged() {
    let on = Lined::new().await;
    let host = &on.stage.host;
    host.merge_queue();
    on.checks_are(CheckState::Passed);
    on.press("one").await;
    on.sweep().await;
    assert!(on.is_held().await);
    host.conflict(1, Some(true));
    // Its host doesn't answer: nothing is said of it, and it is asked again.
    host.fail_next("leaveQueue", Reason::Unreachable, FakeFailure::default());
    on.sweep().await;
    assert_eq!(on.shown().await, waits("one"));
    on.sweep().await;
    assert!(!on.is_held().await);
    let conflicts = "Not merged: it conflicts with main.";
    assert_eq!(on.shown().await, back(conflicts, "one"));

    // Its host won't let go: said so, never as not merged.
    host.conflict(1, Some(false));
    on.press("two").await;
    on.sweep().await;
    assert!(on.is_held().await);
    host.conflict(1, Some(true));
    host.fail_next("leaveQueue", Reason::Rejected, FakeFailure::default());
    on.sweep().await;
    let still = "It conflicts with main. GitHub still has it set to merge: take it out on GitHub.";
    assert_eq!(on.shown().await, back(still, "two"));
}

#[tokio::test]
async fn it_waits_for_each_check_its_host_requires_however_long() {
    let on = Lined::on(FakeServiceOptions {
        rules_of: Some(Arc::new(|_| MergeRules {
            required_checks: RequiredChecks::Named(vec!["test".to_owned(), "e2e".to_owned()]),
            needs: Vec::new(),
            can_bypass_queue: None,
        })),
        ..github()
    })
    .await;
    let ran = |names: Vec<&'static str>| on.ran.lock().unwrap().insert(seen("a"), names);
    ran(vec!["test"]);
    on.press("one").await;
    on.sweep().await;
    on.stage.later(20 * 60).await;
    on.sweep().await;
    assert_eq!(on.merged(), []);
    assert_eq!(on.shown().await, waits("one"));
    ran(vec!["test", "e2e"]);
    on.sweep().await;
    assert_eq!(on.merged(), [(1, MergedHow::Merge)]);
}

#[tokio::test]
async fn checks_the_head_before_had_are_waited_for_and_said_where_they_never_ran() {
    let on = Lined::new().await;
    let ran = |sha: String, names: Vec<&'static str>| on.ran.lock().unwrap().insert(sha, names);
    // The checks of its first commits, as its task heard them; then a push, whose quick check is green at once.
    ran(seen("a"), vec!["lint", "e2e"]);
    on.stage.look().await;
    on.stage.host.push_to(1, Some(&seen("b")));
    ran(seen("b"), vec!["lint"]);
    on.stage.look().await;
    let press = |press: &str| on.stage.line.press(on.pressed(press), seen("b"));
    press("one").await.unwrap();
    on.settled().await;
    on.sweep().await;
    assert_eq!(on.merged(), []);
    assert_eq!(on.shown().await["state"], "waiting");
    on.stage.later(5 * 60).await;
    on.sweep().await;
    assert_eq!(on.merged(), []);
    let never = "Not merged: e2e didn’t run on its latest commits.";
    assert_eq!(on.shown().await, back(never, "one"));
    // Pressed again on the head as it stands, the person takes it as it is.
    press("two").await.unwrap();
    on.settled().await;
    on.sweep().await;
    assert_eq!(on.merged(), [(1, MergedHow::Merge)]);
}

#[tokio::test]
async fn a_press_refused_after_don_t_merge_leaves_nothing_set_to_merge() {
    for stops in [false, true] {
        let held = Held::at("change");
        let mut on = Lined::on(held.options()).await;
        on.stage.host.merge_queue();
        on.checks_are(CheckState::Passed);
        on.press("one").await;
        on.sweep().await;
        assert!(on.is_held().await);
        let line = &on.stage.line;
        // Don't merge, which its host won't have; then a second press, refused as the pull request moved on.
        let no = FakeFailure::default();
        on.stage.host.fail_next("leaveQueue", Reason::Rejected, no);
        on.leave().await;
        assert!(on.is_held().await);
        if stops {
            // Stopped before it was read: only its note is there.
            on.note(&json!({ "press": "two", "state": "asked", "id": "test" }));
            on.stage.later(1).await;
            on.stage.starts_again().await;
            on.stage.line.begin();
            on.settled().await;
        } else {
            held.hold();
            line.press(on.pressed("two"), seen("a")).await.unwrap();
            held.is_reached().await;
            on.stage.host.push_to(1, Some(&seen("b")));
            held.let_on();
            on.settled().await;
        }
        assert!(!on.is_held().await, "{stops}");
        assert_eq!(on.shown().await["press"], "two");
        assert_eq!(on.shown().await["state"], "sent_back");
    }
}
