//! A turn's place (waitingTurns.test.ts, turnsKept.test.ts and busy.test.ts there).

use std::panic::Location;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use althar_record::Writing;
use althar_rt_store::ActError;
use althar_rt_store::live::{LeftShown, LiveEvent};

use crate::stage::{Stage, session, stopped, task, thread};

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

/// Waits until something is so, which another thread makes so.
#[track_caller]
fn until(so: impl Fn() -> bool) -> impl Future<Output = ()> {
    let from = Location::caller();
    async move {
        let began = Instant::now();
        while !so() {
            assert!(
                began.elapsed() < Duration::from_secs(20),
                "not so at {from}"
            );
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }
}

/// A stage with room for one, whose second task's lead waits to give a turn, the place just freed.
async fn waits_with_room() -> Stage {
    let stage = Stage::of(1).await;
    stage.at_work(1);
    stage.at_work(2);
    stage.step_done(2);
    stage.on(2, |session| session.in_turn = false);
    assert!(stage.asks(2, false).await.is_none());
    stage.step_done(1);
    stage.on(1, |session| session.in_turn = false);
    stage
}

#[tokio::test(flavor = "multi_thread")]
async fn one_stopped_as_it_is_given_its_place_gives_it_back() {
    let stage = waits_with_room().await;
    stage.end_is_owed(2);
    // The write that says it waits no more is held up, its place decided on already.
    let (writes, held) = mpsc::channel::<()>();
    let holds = (stage.home.ledger).write(None, move |_: &Writing<'_>| {
        let _ = held.recv();
        Ok::<_, ActError>(())
    });
    let stopped_meanwhile = async {
        stage.busy.wake();
        until(|| stage.busy() == 1).await;
        stage.stops(2);
        until(|| stage.busy() == 0).await;
        drop(writes);
    };
    let (holds, ()) = tokio::join!(holds, stopped_meanwhile);
    holds.unwrap();
    stage.home.background.settled().await;
    let waiting = "SELECT id FROM threads WHERE waits_for_place IS NOT NULL";
    assert!(stage.column::<String>(waiting).is_empty());
    assert!(stage.stand.started.lock().unwrap().is_empty());
    // It is another's now.
    stage.waits(3);
    stage.look().await;
    assert_eq!(stage.started(), [task(3)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_stopped_while_the_queue_is_looked_at_is_not_started_again() {
    let stage = waits_with_room().await;
    // The look is held once it has read what waits, as it asks who is at work.
    let (seen, looks) = mpsc::channel::<()>();
    let (goes, held) = mpsc::channel::<()>();
    let mut asks = 0;
    *stage.stand.asked.lock().unwrap() = Some(Box::new(move || {
        asks += 1;
        if asks == 2 {
            let _ = seen.send(());
            let _ = held.recv();
        }
    }));
    stage.busy.wake();
    tokio::task::block_in_place(|| looks.recv()).unwrap();
    stage.ends.unowed(&stopped(2));
    let waiting = "SELECT id FROM threads WHERE waits_for_place IS NOT NULL";
    until(|| stage.column::<String>(waiting).is_empty()).await;
    drop(goes);
    stage.home.background.settled().await;
    *stage.stand.asked.lock().unwrap() = None;
    stage.gone(2);
    assert!(stage.stand.started.lock().unwrap().is_empty());
    assert!(stage.stand.woken.lock().unwrap().is_empty());
    stage.waits(3);
    stage.look().await;
    assert_eq!(stage.started(), [task(3)]);
}
