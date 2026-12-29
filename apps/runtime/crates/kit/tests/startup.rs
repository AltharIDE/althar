//! What a launch waits for and says of its stages (packages/runtime/tests/kit/background/startup.test.ts). Its first two
//! cases build the whole runtime, its store and git, and wait for the runtime's composition root; the third is ported
//! here, with the stages' log the TypeScript keeps in runtime.log.

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use althar_kit::background::{AfterOpen, Background, Scope, after_open, startup};
use althar_kit::clock::{Clock, SteppedClock};
use support::{aside, field, logged};

#[tokio::test(flavor = "current_thread")]
async fn interrupts_work_waiting_for_the_first_screen_when_the_runtime_closes() {
    let (gate, opener) = AfterOpen::gate();
    let ran = Arc::new(AtomicBool::new(false));
    let waiting = {
        let ran = ran.clone();
        aside(async move {
            after_open(&gate, async move { ran.store(true, Ordering::SeqCst) }).await;
        })
    };
    tokio::task::yield_now().await;
    waiting.interrupt();
    assert!(waiting.join().await.is_interrupted());
    opener.open();
    tokio::task::yield_now().await;
    assert!(!ran.load(Ordering::SeqCst));
}

#[tokio::test(flavor = "current_thread")]
async fn starts_work_at_once_without_a_gate_and_once_the_first_screen_is_shown_with_one() {
    after_open(&AfterOpen::immediate(), async {}).await;
    let (gate, opener) = AfterOpen::gate();
    let ran = Arc::new(AtomicBool::new(false));
    let waiting = {
        let ran = ran.clone();
        aside(
            async move { after_open(&gate, async move { ran.store(true, Ordering::SeqCst) }).await },
        )
    };
    tokio::task::yield_now().await;
    assert!(!ran.load(Ordering::SeqCst));
    opener.open();
    assert!(waiting.join().await.done().is_some());
    assert!(ran.load(Ordering::SeqCst));
}

#[tokio::test(flavor = "current_thread")]
async fn settles_while_work_waits_for_the_first_screen_and_not_once_it_is_shown() {
    let background = Background::new(SteppedClock::at(0).shared());
    let scope = Scope::new();
    let ran = Arc::new(AtomicBool::new(false));
    let work = |ran: Arc<AtomicBool>| async move {
        tokio::task::yield_now().await;
        ran.store(true, Ordering::SeqCst);
    };
    let (gate, opener) = AfterOpen::gate();
    background.after_open("looks", &scope, gate, work(ran.clone()));
    background.settled().await;
    assert!(!ran.load(Ordering::SeqCst));
    // Late, so settling waits for it only because its start is known from the moment the gate opens.
    let _late = background.late(20);
    opener.open();
    background.settled().await;
    assert!(ran.swap(false, Ordering::SeqCst));
    background.after_open("looks", &scope, AfterOpen::immediate(), work(ran.clone()));
    background.settled().await;
    assert!(ran.load(Ordering::SeqCst));
    scope.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn says_each_stage_as_it_starts_and_ends_with_how_long_it_took() {
    let (log, _guard) = logged();
    let clock = SteppedClock::at(1_000);
    let shared = clock.shared();
    let built = {
        let (shared, sleeping) = (shared.clone(), clock.clone());
        aside(async move {
            startup(&shared, "store", async move {
                sleeping.sleep(Duration::from_millis(40)).await;
                Ok::<_, String>(())
            })
            .await
        })
    };
    clock.advance(Duration::from_millis(40)).await;
    assert!(built.join().await.done().is_some());
    let failed: Result<(), &str> = startup(&shared, "migrations", async { Err("refused") }).await;
    assert!(failed.is_err());
    assert_eq!(
        log.said(),
        [
            (
                "Startup".to_owned(),
                vec![
                    field("at_ms", "1000"),
                    field("phase", "start"),
                    field("stage", "store")
                ]
            ),
            (
                "Startup".to_owned(),
                vec![
                    field("at_ms", "1040"),
                    field("duration_ms", "40"),
                    field("phase", "done"),
                    field("stage", "store")
                ]
            ),
            (
                "Startup".to_owned(),
                vec![
                    field("at_ms", "1040"),
                    field("phase", "start"),
                    field("stage", "migrations")
                ]
            ),
            (
                "Startup".to_owned(),
                vec![
                    field("at_ms", "1040"),
                    field("duration_ms", "0"),
                    field("phase", "failed"),
                    field("stage", "migrations")
                ]
            ),
        ]
    );
    assert_eq!(clock.now_millis(), 1040);
}
