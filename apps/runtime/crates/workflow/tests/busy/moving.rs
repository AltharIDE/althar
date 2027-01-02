//! The person's own order of Up next (upNextMoves.test.ts and the orders of sanitySlots.test.ts there).

use crate::stage::{Stage, task};

async fn stage() -> Stage {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    for n in [2, 3, 4] {
        stage.waits(n);
    }
    stage.look().await;
    stage
}

async fn moves(stage: &Stage, n: u32, to: i64, joining: bool) -> bool {
    let busy = stage.busy.clone();
    let moved = (stage.home.ledger).write(None, move |writing| {
        busy.move_to(writing, &task(n), to, joining)
    });
    let moved = moved.await.unwrap();
    stage.home.background.settled().await;
    moved
}

/// What starts as each place frees, until nothing waits.
async fn starts(stage: &Stage) -> Vec<String> {
    let mut all = Vec::new();
    let mut done = 1;
    loop {
        stage.step_done(done);
        stage.on(done, |session| session.in_turn = false);
        stage.look().await;
        let started = stage.started();
        let Some(one) = started.first() else {
            return all;
        };
        assert_eq!(started.len(), 1);
        done = one.trim_start_matches("task_").parse().unwrap();
        all.push(one.clone());
        stage.let_go().await;
    }
}

#[tokio::test]
async fn one_moved_to_the_front_starts_first_and_one_that_joins_later_last() {
    let stage = stage().await;
    assert!(moves(&stage, 4, 0, false).await);
    stage.waits(5);
    assert_eq!(starts(&stage).await, [4, 2, 3, 5].map(task));
    assert!(
        stage.line().iter().all(Option::is_none),
        "at work, none is put anywhere"
    );
}

#[tokio::test]
async fn back_in_the_order_they_came_nothing_is_the_persons() {
    let stage = stage().await;
    assert!(moves(&stage, 3, 0, false).await);
    assert!(stage.line().iter().any(Option::is_some));
    assert!(moves(&stage, 3, 1, false).await);
    assert!(stage.line().iter().all(Option::is_none));
}

#[tokio::test]
async fn oldest_first_puts_them_back() {
    let stage = stage().await;
    assert!(moves(&stage, 4, 1, false).await);
    let busy = stage.busy.clone();
    let project = crate::support::home::PROJECT;
    let put = (stage.home.ledger).write(None, move |writing| busy.oldest_first(writing, project));
    put.await.unwrap();
    assert_eq!(starts(&stage).await, [2, 3, 4].map(task));
}

#[tokio::test]
async fn one_that_doesnt_wait_moves_nowhere_unless_it_joins() {
    let stage = stage().await;
    assert!(!moves(&stage, 1, 0, false).await);
    assert!(!moves(&stage, 9, 0, true).await);
    assert!(moves(&stage, 1, 9, true).await);
    assert!(stage.line()[0].is_some(), "it stands there once it waits");
}
