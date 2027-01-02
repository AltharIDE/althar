//! Which of what waits is given a place (busy.test.ts, nothingAtWork.test.ts, quickLane.test.ts and busyPressure.test.ts there).

use althar_kit::machine::pressure::MemoryLevel;
use althar_rt_read::standing::line::queue::Order;
use althar_rt_workflow::busy::{Entering, Follows};

use std::sync::atomic::Ordering;

use crate::stage::{Stage, task};

const SMALL: &str = r#"{"steps":[{"key":"implement","effort":"low","skipped":false}]}"#;

#[tokio::test]
async fn what_fits_starts_the_oldest_first_and_the_next_once_a_place_frees() {
    let stage = Stage::of(2).await;
    for n in [3, 1, 2] {
        stage.waits(n);
    }
    stage.look().await;
    assert_eq!(stage.started(), [task(1), task(2)]);
    // Held, though the store doesn't say yet that they are under way.
    stage.look().await;
    assert_eq!(stage.started().len(), 2);
    stage.let_go().await;
    stage.look().await;
    assert!(stage.started().is_empty());
    stage.step_done(1);
    stage.look().await;
    assert_eq!(stage.started(), [task(3)]);
}

#[tokio::test]
async fn what_the_person_did_starts_though_every_place_is_taken() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.waits(2);
    stage.waits_as(3, "resume", "{}");
    stage.look().await;
    assert_eq!(stage.started(), [task(3)]);
}

#[tokio::test]
async fn one_nobody_can_start_yet_is_given_no_place_and_stands_before_nothing() {
    let stage = Stage::of(1).await;
    stage.steps.only_first.store(true, Ordering::Relaxed);
    stage.waits_as(1, "answered", "{}");
    stage.waits(2);
    // Settles: one given its place only to be left where it was would be given it again for ever.
    stage.look().await;
    assert_eq!(stage.started(), [task(2)]);
    stage.let_go().await;
    stage.step_done(2);
    stage.look().await;
    assert!(stage.started().is_empty());
    // Nor does new work stand behind it.
    let busy = stage.busy.clone();
    let place = (stage.home.ledger).write(None, move |writing| {
        busy.enter(writing, &Entering::first(&task(3)))
    });
    let place = place.await.unwrap();
    assert!(place.is_some());
}

#[tokio::test]
async fn as_althar_quits_nothing_is_given_what_its_agents_free() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.waits(2);
    stage.waits_as(3, "resume", "{}");
    stage.busy.closes();
    stage.stops(1);
    stage.step_done(1);
    stage.look().await;
    assert!(stage.started().is_empty());
    let held = "SELECT id FROM node_attempts WHERE state = 'held'";
    assert_eq!(stage.column::<String>(held).len(), 2);
}

#[tokio::test]
async fn one_started_anyway_stands_as_the_persons() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.waits(2);
    stage.waits(3);
    stage.look().await;
    assert!(stage.started().is_empty());
    assert!(stage.busy.start_now(&task(3)).await.unwrap());
    stage.look().await;
    assert_eq!(stage.started(), [task(3)]);
    assert!(!stage.busy.start_now(&task(9)).await.unwrap());
}

#[tokio::test]
async fn offline_nothing_but_what_the_person_did_starts() {
    let stage = Stage::of(4).await;
    stage.online.set(false);
    stage.waits(1);
    stage.waits_as(2, "resume", "{}");
    stage.look().await;
    assert_eq!(stage.started(), [task(2)]);
    stage.online.set(true);
    stage.home.background.settled().await;
    assert_eq!(stage.started(), [task(2), task(1)]);
}

#[tokio::test]
async fn a_task_planned_small_has_one_place_beyond_the_number() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.waits(2);
    stage.waits_as(3, "start", SMALL);
    stage.waits_as(4, "start", SMALL);
    stage.look().await;
    assert_eq!(stage.started(), [task(3)]);
}

#[tokio::test]
async fn what_was_left_running_never_takes_the_last_place_and_lends_its_own() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.leaves(1);
    stage.step_done(1);
    stage.waits(2);
    stage.look().await;
    assert_eq!(stage.started(), [task(2)], "no agent is at work");
    // The place it kept is the other's now: its own next work waits as any does.
    stage.let_go().await;
    assert!(stage.asks(1, false).await.is_none());
    // And has it again by its turn.
    stage.step_done(2);
    stage.look().await;
    assert_eq!(
        *stage.stand.woken.lock().unwrap(),
        [crate::stage::thread(1)]
    );
}

#[tokio::test]
async fn beside_an_agent_what_was_left_running_counts() {
    let stage = Stage::of(2).await;
    stage.at_work(1);
    stage.at_work(2);
    stage.leaves(2);
    stage.step_done(2);
    stage.waits(3);
    stage.look().await;
    assert!(stage.started().is_empty());
    stage.on(2, |session| session.left.clear());
    stage.look().await;
    assert_eq!(stage.started(), [task(3)]);
}

#[tokio::test]
async fn a_step_after_another_takes_its_place_ahead_of_what_waits() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.waits(2);
    stage.look().await;
    let enters = |follows| {
        let busy = stage.busy.clone();
        let entering = Entering {
            review: true,
            follows,
            order: Order::Underway,
            ..Entering::first(&task(1))
        };
        (stage.home.ledger).write(None, move |writing| busy.enter(writing, &entering))
    };
    assert!(enters(None).await.unwrap().is_none());
    let place = enters(Some(Follows::Lead)).await.unwrap();
    assert!(place.is_some());
    // Its lead done, its review has the one place there is.
    stage.step_done(1);
    stage.on(1, |session| session.in_turn = false);
    stage.look().await;
    assert!(stage.started().is_empty());
    drop(place);
    stage.look().await;
    assert_eq!(stage.started(), [task(2)]);
}

#[tokio::test]
async fn a_place_decided_on_is_let_go_of_as_its_transaction_fails() {
    let stage = Stage::of(1).await;
    stage.waits(1);
    stage.run("UPDATE runs SET state = 'suspended'");
    let busy = stage.busy.clone();
    let failed = stage.home.ledger.write(None, move |writing| {
        let place = busy.enter(writing, &Entering::first(&task(1)))?;
        assert!(place.is_some());
        Err::<(), _>(althar_rt_store::ActError::owed("the rest of it"))
    });
    failed.await.unwrap_err();
    stage.waits(2);
    stage.look().await;
    assert_eq!(stage.started(), [task(2)]);
}

#[tokio::test]
async fn work_that_waited_beside_its_tasks_agent_has_its_place_first_once_it_frees() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    // Another task under way has waited longer.
    stage.waits_as(2, "review", "{}");
    stage.turn_reached(2);
    let reviews = r#"{"place":{"how":"review"},"since":"2026-11-02T08:00:30.000Z"}"#;
    stage.run(&format!(
        "INSERT INTO nodes (id, project_id, execution_id, node_key, iteration, type, added_in_revision, config, state, created_at)
           SELECT 'node_0000000000000000000000000000000e', project_id, execution_id, 'review', 1, type, 1, config, state, created_at FROM nodes
             WHERE execution_id = 'wexe_{:032}';
         INSERT INTO node_attempts (id, project_id, node_id, attempt_number, run_attempt_id, controller_generation, state,
             hold_reason, output, admitted_at)
           SELECT 'natt_0000000000000000000000000000000e', project_id, 'node_0000000000000000000000000000000e', 1, run_attempt_id, 1, 'held', 'machine_busy', '{reviews}', admitted_at
             FROM node_attempts WHERE id = 'natt_{:032}'",
        1, 1
    ));
    stage.look().await;
    assert!(stage.started().is_empty());
    stage.step_done(1);
    stage.on(1, |session| session.in_turn = false);
    stage.look().await;
    assert_eq!(stage.started(), [task(1)]);
}

#[tokio::test]
async fn short_of_memory_one_works_and_what_is_held_back_says_why() {
    let stage = Stage::of(3).await;
    stage.at_work(1);
    stage.waits(2);
    *stage.level.lock().unwrap() = Some(MemoryLevel::Critical);
    // The queue was looked at before the computer was: what fits by then has started.
    stage.look().await;
    stage.let_go().await;
    stage.later(5).await;
    stage.waits(3);
    stage.look().await;
    assert!(stage.started().is_empty());
    let busy = stage.busy.clone();
    let now = busy.now(&stage.home.beside).unwrap();
    assert_eq!((now.configured, now.capacity.count, now.waiting), (3, 1, 1));
    assert_eq!(now.capacity.why.map(|why| why.as_str()), Some("memory"));
    *stage.level.lock().unwrap() = Some(MemoryLevel::Normal);
    for _ in 0..15 {
        stage.later(5).await;
    }
    assert_eq!(stage.started(), [task(3)]);
    stage.closes().await;
}

#[tokio::test]
async fn short_of_memory_what_the_persons_number_has_room_for_is_held_back_and_may_start_anyway() {
    let stage = Stage::of(3).await;
    *stage.level.lock().unwrap() = Some(MemoryLevel::Critical);
    stage.at_work(1);
    stage.look().await;
    stage.later(5).await;
    for n in [2, 3, 4] {
        stage.waits(n);
    }
    stage.look().await;
    assert!(stage.started().is_empty());
    assert_eq!(stage.held_back(), [task(2), task(3)]);
    assert!(stage.busy.start_now(&task(2)).await.unwrap());
    stage.home.background.settled().await;
    assert_eq!(stage.started(), [task(2)]);
    stage.let_go().await;
    stage.look().await;
    // It is at work, one of the person's three: the next of them is the one held back.
    assert_eq!(stage.held_back(), [task(3)]);
    assert!(!stage.busy.start_now(&task(2)).await.unwrap());
    stage.closes().await;
}

#[tokio::test]
async fn a_computer_that_cant_be_asked_any_more_gives_every_place_back() {
    let stage = Stage::of(2).await;
    *stage.level.lock().unwrap() = Some(MemoryLevel::Critical);
    stage.at_work(1);
    stage.look().await;
    stage.later(5).await;
    stage.waits(2);
    stage.look().await;
    assert!(stage.started().is_empty());
    *stage.level.lock().unwrap() = None;
    stage.later(5).await;
    assert_eq!(stage.started(), [task(2)]);
    let now = stage.busy.now(&stage.home.beside).unwrap();
    assert_eq!((now.capacity.count, now.capacity.why), (2, None));
    stage.closes().await;
}

#[tokio::test]
async fn nothing_has_a_place_until_the_launch_is_up_however_it_is_woken() {
    let stage = Stage::launching(1).await;
    stage.waits(2);
    stage.look().await;
    stage.later(5).await;
    assert!(stage.started().is_empty());
    // What a restart stopped waits again by then, and had its place first.
    stage.waits_as(1, "restart", "{}");
    stage.busy.launched();
    stage.home.background.settled().await;
    assert_eq!(stage.started(), [task(1)]);
    stage.closes().await;
}

#[tokio::test]
async fn one_automation_s_run_works_at_a_time_and_after_everything_else() {
    let stage = Stage::of(3).await;
    for n in 1..=3 {
        stage.waits(n);
    }
    stage.automated(1);
    stage.automated(2);
    stage.look().await;
    assert_eq!(stage.started(), [task(3), task(1)]);
    stage.let_go().await;
    stage.look().await;
    assert!(stage.started().is_empty(), "a place is free");
    stage.step_done(1);
    stage.look().await;
    assert_eq!(stage.started(), [task(2)]);
}

#[tokio::test]
async fn a_finished_tasks_records_take_no_place() {
    for state in ["done", "abandoned"] {
        let stage = Stage::of(1).await;
        stage.at_work(1);
        stage.waits(2);
        stage.look().await;
        assert!(stage.started().is_empty());
        stage.gone(1);
        stage.run(&format!(
            "UPDATE tasks SET state = '{state}' WHERE id = '{}'",
            task(1)
        ));
        stage.look().await;
        assert_eq!(stage.started(), [task(2)], "{state}");
    }
}
