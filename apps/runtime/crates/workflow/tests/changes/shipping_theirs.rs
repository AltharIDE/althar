//! A Ship of several changes, one from a branch only the person pushes to: that one is left to them, said once, and the others
//! go; it is refused whole only where nothing else is left.

use althar_connectors::errors::Reason;
use althar_connectors::testing::FakeFailure;
use althar_rt_workflow::failed::Failed;

use crate::opening::{BRANCH, Ready};
use crate::shipping::{LEFT, RUNS, SAID, route};
use crate::shipping_several::{DETAIL, WAITS, again, both_open, lanes_third};
use crate::waiting::commit;

const THEIRS: &str = "PR #2 is from althar/ship-it, a default or protected branch, so its commits are yours to push.";

/// The first change's pull request is one the task was attached to, from a branch its host protects.
fn guards(on: &Ready) {
    on.stage.host.protect(BRANCH);
    on.stage.run(
        "UPDATE external_links SET snapshot = json_set(snapshot, '$.attached', json('true'))
           WHERE snapshot ->> '$.number' = 2",
    );
}

/// How often the thread says the first is the person's to push.
fn said(on: &Ready) -> usize {
    let all = on.stage.column::<String>(SAID);
    all.iter().filter(|one| one.contains(THEIRS)).count()
}

#[tokio::test]
async fn one_from_a_protected_branch_is_left_to_the_person_and_the_other_goes_and_merges() {
    // Known as theirs only once its host is asked, as the first of them goes up.
    for last in [false, true] {
        let (on, lanes) = both_open().await;
        guards(&on);
        if last {
            on.stage.run(
                "UPDATE folders SET created_at = '2026-11-02T08:00:02.000Z' WHERE name = 'retry'",
            );
        }
        let was = on.there(BRANCH);
        on.commits("c.txt", "three");
        commit(&lanes, "lanes.txt", "taller still");
        on.holds();
        on.ship("merge").await.unwrap();
        on.stage.later(5).await;
        assert!(
            on.lanes_there().starts_with("taller still"),
            "{:?}",
            on.lines()
        );
        assert_eq!(on.numbers(), [3]);
        assert_eq!(on.there(BRANCH), was);
        assert_eq!(on.stage.column::<String>(WAITS), ["retry 0", "lanes 0"]);
        let runs = on.stage.column::<String>(RUNS);
        assert!(runs.iter().all(|state| state == "succeeded"), "{runs:?}");
        assert_eq!(said(&on), 1, "{:?}", on.stage.column::<String>(SAID));
    }
}

#[tokio::test]
async fn tried_again_the_other_goes_and_with_nothing_else_waiting_it_is_refused() {
    let (on, lanes) = both_open().await;
    guards(&on);
    let was = on.there(BRANCH);
    on.commits("c.txt", "three");
    commit(&lanes, "lanes.txt", "taller still");
    on.holds();
    // Its host doesn't answer as the first is looked at.
    let host = &on.stage.host;
    host.fail_next("isProtected", Reason::Unreachable, FakeFailure::default());
    on.ship("push").await.unwrap();
    assert_eq!(on.stage.column::<String>(DETAIL).len(), 1);
    on.answers(again()).await.unwrap();
    on.stage.later(5).await;
    assert!(
        on.lanes_there().starts_with("taller still"),
        "{:?}",
        on.lines()
    );
    assert_eq!(said(&on), 1);

    // Known now, it is left as the person presses.
    commit(&lanes, "lanes.txt", "tallest");
    on.ship("push").await.unwrap();
    on.stage.later(5).await;
    assert!(on.lanes_there().starts_with("tallest"));
    assert_eq!(said(&on), 2);
    let runs = on.stage.column::<String>(RUNS);
    match on.ship("push").await {
        Err(Failed::Refused(why)) => assert_eq!(why, format!("Nothing went up: {THEIRS}")),
        other => panic!("{other:?}"),
    }
    assert_eq!(on.stage.column::<String>(RUNS), runs);
    assert_eq!(on.there(BRANCH), was);
}

#[tokio::test]
async fn cut_short_past_its_push_it_says_so_and_refuses_nothing() {
    let (mut on, lanes) = both_open().await;
    guards(&on);
    commit(&lanes, "lanes.txt", "taller still");
    on.commits("c.txt", "three");
    // Shipped as one: both are of the change that goes.
    on.stage.run("UPDATE folders SET name = 'both'");
    on.holds();
    // Stopped once it went up, before it is said.
    on.stops_at("INSERT ON thread_items WHEN NEW.kind = 'step_result'");
    on.ship("push").await.unwrap();
    assert!(on.lanes_there().starts_with("taller still"));
    on.goes_on();
    on.stage.run(LEFT);
    on.restarts(true).await;
    on.stage.later(5).await;
    assert_eq!(on.stage.column::<String>(DETAIL), [""; 0]);
    assert_eq!(said(&on), 1, "{:?}", on.lines());
}

#[tokio::test]
async fn one_stacked_on_it_goes_up_and_merges_neither() {
    let on = Ready::hosted(lanes_third).await.with_plan("");
    on.open().await.unwrap();
    let (on, lanes) = Ready::of_two(on, true).await;
    on.ships(Some("lanes"), route("push")).await.unwrap();
    on.stage.later(5).await;
    assert_eq!(on.opened().len(), 2, "{:?}", on.stage.lines());
    guards(&on);
    on.commits("c.txt", "three");
    commit(&lanes, "lanes.txt", "taller still");
    on.holds();
    on.ship("merge").await.unwrap();
    on.stage.later(5).await;
    assert!(
        on.lanes_there().starts_with("taller still"),
        "{:?}",
        on.lines()
    );
    assert_eq!(on.numbers(), [0; 0]);
    let said = "Not merged: PR #3 is stacked on PR #2, whose commits are yours to push.";
    assert!(on.says(said), "{:?}", on.lines());
}
