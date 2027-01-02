//! Messages sent in a burst (packages/runtime/tests/sessions/input/inputBatches.test.ts, ported case for case).
#![allow(
    clippy::disallowed_methods,
    reason = "a test sends as a client does, beside itself"
)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::background::{Background, Latch, Scope};
use althar_kit::clock::SteppedClock;
use althar_rt_sessions::input::batches::{INPUT_QUIET, InputBatches};

const MOMENT: Duration = Duration::from_millis(1);

type Said = Arc<Mutex<Vec<String>>>;

fn say(said: &Said, words: &str) {
    said.lock().unwrap().push(words.to_owned());
}

fn all(said: &Said) -> Vec<String> {
    said.lock().unwrap().clone()
}

fn latch() -> Arc<Latch> {
    Arc::default()
}

fn batches() -> (InputBatches, SteppedClock, Said) {
    let (clock, flushed) = (SteppedClock::new(), Said::default());
    let told = Arc::clone(&flushed);
    let background = Background::new(clock.shared());
    let batches = InputBatches::new(background, Scope::new(), move |thread| {
        say(&told, &thread);
        std::future::ready(())
    });
    (batches, clock, flushed)
}

#[tokio::test]
async fn a_burst_waits_for_quiet_after_its_last_message_and_flushes_once() {
    let (batches, clock, flushed) = batches();
    batches.hold("thread", async {}).await;
    clock.advance(INPUT_QUIET - MOMENT).await;
    assert_eq!(all(&flushed), Vec::<String>::new());
    batches.hold("thread", async {}).await;
    clock.advance(MOMENT).await;
    assert_eq!(all(&flushed), Vec::<String>::new());
    assert!(batches.pending("thread"));
    clock.advance(INPUT_QUIET - MOMENT).await;
    batches.ready("thread").await;
    assert_eq!(all(&flushed), ["thread"]);
    assert!(!batches.pending("thread"));
}

#[tokio::test]
async fn a_message_being_prepared_holds_its_thread_and_no_other_until_it_is_done_or_given_up() {
    let (batches, clock, flushed) = batches();
    let (entered, release, accepted) = (latch(), latch(), Said::default());
    let first = tokio::spawn({
        let (batches, entered, release, accepted) = (
            batches.clone(),
            Arc::clone(&entered),
            Arc::clone(&release),
            Arc::clone(&accepted),
        );
        async move {
            let accepting = async {
                entered.open();
                release.wait().await;
                say(&accepted, "first");
            };
            batches.accepting("thread", accepting).await;
        }
    });
    entered.wait().await;
    let second = tokio::spawn({
        let (batches, accepted) = (batches.clone(), Arc::clone(&accepted));
        async move {
            let accepting = async { say(&accepted, "second") };
            batches.accepting("thread", accepting).await;
        }
    });
    batches.accepting("other", async {}).await;
    clock.advance(INPUT_QUIET).await;
    batches.ready("other").await;
    assert_eq!(all(&accepted), Vec::<String>::new());
    assert_eq!(all(&flushed), ["other"]);
    release.open();
    first.await.unwrap();
    second.await.unwrap();
    assert_eq!(all(&accepted), ["first", "second"]);
    clock.advance(INPUT_QUIET).await;
    batches.ready("thread").await;
    assert_eq!(all(&flushed), ["other", "thread"]);

    let entered = latch();
    let cancelled = tokio::spawn({
        let (batches, entered) = (batches.clone(), Arc::clone(&entered));
        async move {
            let accepting = async {
                entered.open();
                std::future::pending::<()>().await;
            };
            batches.accepting("thread", accepting).await;
        }
    });
    entered.wait().await;
    cancelled.abort();
    assert!(cancelled.await.unwrap_err().is_cancelled());
    clock.advance(INPUT_QUIET).await;
    batches.ready("thread").await;
    assert!(!batches.pending("thread"));
}

#[tokio::test]
async fn a_message_sent_as_a_burst_is_flushed_keeps_it_open_until_it_is_quiet_again() {
    let clock = SteppedClock::new();
    let flushed = Said::default();
    let (reached, go_on) = (latch(), latch());
    let batches = InputBatches::new(Background::new(clock.shared()), Scope::new(), {
        let (flushed, reached, go_on) = (
            Arc::clone(&flushed),
            Arc::clone(&reached),
            Arc::clone(&go_on),
        );
        move |thread| {
            say(&flushed, &thread);
            let (reached, go_on) = (Arc::clone(&reached), Arc::clone(&go_on));
            async move {
                reached.open();
                go_on.wait().await;
            }
        }
    });
    batches.hold("thread", async {}).await;
    clock.advance(INPUT_QUIET).await;
    reached.wait().await;
    batches.hold("thread", async {}).await;
    go_on.open();
    clock.advance(INPUT_QUIET - MOMENT).await;
    assert!(batches.pending("thread"));
    assert_eq!(all(&flushed), ["thread"]);
    clock.advance(MOMENT).await;
    batches.ready("thread").await;
    assert_eq!(all(&flushed), ["thread", "thread"]);
}

#[tokio::test]
async fn an_agent_started_and_told_nothing_leaves_no_quiet_to_wait_for_and_nothing_to_do() {
    let (batches, clock, flushed) = batches();
    batches
        .starting("thread", async { assert!(batches.pending("thread")) })
        .await;
    batches.ready("thread").await;
    assert_eq!(all(&flushed), Vec::<String>::new());

    let told = async { batches.hold("thread", async {}).await };
    batches.starting("thread", told).await;
    clock.advance(INPUT_QUIET - MOMENT).await;
    assert!(batches.pending("thread"));
    clock.advance(MOMENT).await;
    batches.ready("thread").await;
    assert_eq!(all(&flushed), ["thread"]);
}
