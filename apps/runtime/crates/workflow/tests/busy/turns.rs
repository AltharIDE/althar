//! A turn's place (waitingTurns.test.ts, turnsKept.test.ts and busy.test.ts there).

use althar_rt_store::live::{LeftShown, LiveEvent};

use crate::stage::{Stage, session, task, thread};

#[tokio::test]
async fn a_turn_althar_asks_for_waits_and_is_told_as_there_is_a_place() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.at_work(2);
    stage.step_done(2);
    stage.on(2, |session| session.in_turn = false);
    assert!(stage.asks(2, false).await.is_none());
    let since = "SELECT waits_for_place FROM threads WHERE waits_for_place IS NOT NULL";
    let first = stage.column::<String>(since);
    assert_eq!(first.len(), 1);
    stage
        .home
        .clock
        .advance(std::time::Duration::from_secs(1))
        .await;
    assert!(stage.asks(2, false).await.is_none());
    assert_eq!(stage.column::<String>(since), first, "it keeps its turn");
    stage.step_done(1);
    stage.on(1, |session| session.in_turn = false);
    stage.look().await;
    assert_eq!(*stage.stand.woken.lock().unwrap(), [thread(2)]);
    assert!(stage.column::<String>(since).is_empty());
    // Kept for it until it asks: nothing else starts meanwhile.
    stage.waits(3);
    stage.look().await;
    assert!(stage.started().is_empty());
    let place = stage.asks(2, false).await;
    assert!(place.is_some());
    stage.on(2, |session| session.in_turn = true);
    drop(place);
    stage.look().await;
    assert!(stage.started().is_empty());
}

#[tokio::test]
async fn the_persons_turn_never_waits() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.at_work(2);
    stage.step_done(2);
    stage.on(2, |session| session.in_turn = false);
    assert!(stage.asks(2, true).await.is_some());
}

#[tokio::test]
async fn one_with_no_turn_to_give_after_all_lets_go_of_its_place() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.at_work(2);
    stage.step_done(2);
    stage.on(2, |session| session.in_turn = false);
    assert!(stage.asks(2, false).await.is_none());
    stage.step_done(1);
    stage.on(1, |session| session.in_turn = false);
    stage.look().await;
    stage.waits(3);
    stage.look().await;
    assert!(stage.started().is_empty());
    stage.busy.asks_no_more(&thread(2));
    stage.look().await;
    assert_eq!(stage.started(), [task(3)]);
}

#[tokio::test]
async fn let_go_it_waits_no_more_and_leaves_up_next() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.at_work(2);
    stage.step_done(2);
    stage.on(2, |session| session.in_turn = false);
    assert!(stage.asks(2, false).await.is_none());
    assert_eq!(stage.busy.let_go(&task(2)).await.unwrap(), [thread(2)]);
    assert!(stage.busy.let_go(&task(2)).await.unwrap().is_empty());
    stage.step_done(1);
    stage.on(1, |session| session.in_turn = false);
    stage.look().await;
    assert!(stage.stand.woken.lock().unwrap().is_empty());
}

#[tokio::test]
async fn one_that_waited_as_althar_stopped_starts_its_agent_again() {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.step_done(1);
    stage.gone(1);
    let at = "2026-11-02T08:00:01.000Z";
    stage.run(&format!(
        "UPDATE threads SET waits_for_place = '{at}' WHERE id = '{}'",
        thread(1)
    ));
    stage.look().await;
    assert_eq!(*stage.stand.started.lock().unwrap(), [thread(1)]);
    // No agent was ever on it here: it waits no more.
    let waiting = "SELECT id FROM threads WHERE waits_for_place IS NOT NULL";
    assert!(stage.column::<String>(waiting).is_empty());
}

#[tokio::test]
async fn a_server_that_sits_idle_takes_no_place() {
    let stage = Stage::of(2).await;
    stage.at_work(1);
    stage.at_work(2);
    stage.leaves(2);
    stage.step_done(2);
    stage.waits(3);
    stage.look().await;
    assert!(stage.started().is_empty());
    let left = LeftShown {
        ended: Some(("2026-11-02T08:00:10.000Z".to_owned(), Some(0))),
        ..LeftShown::default()
    };
    stage.on(2, |session| session.left = vec![left.clone()]);
    stage.tell(LiveEvent::Background {
        thread_id: thread(2),
        background: [left].into(),
    });
    stage.home.background.settled().await;
    assert_eq!(stage.started(), [task(3)]);
    assert_eq!(session(2).len(), 37);
}
