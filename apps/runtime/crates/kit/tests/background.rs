//! Background work by name (packages/runtime/tests/kit/background/background.test.ts, ported case for case): each loop
//! run in its scope, failing and stopping as it did, and known by name to a test, which can wait until no round is under
//! way and run a timer loop's next round now, rather than wait for its time to pass. Neither needs the test's clock to
//! move.

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::aside;

use althar_kit::background::{
    Background, Exit, FINISHES_WITHIN, First, Latch, Queue, Scope, TickError, WorkInfo,
};
use althar_kit::clock::SteppedClock;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

/// A registry of its own on a clock that stands still, and a scope its work runs in.
fn registry() -> (Background, SteppedClock, Scope) {
    let clock = SteppedClock::new();
    (Background::new(clock.shared()), clock, Scope::new())
}

/// What the registry says of the work of that name.
fn named(background: &Background, name: &str) -> Option<WorkInfo> {
    background
        .running()
        .into_iter()
        .find(|work| work.name == name)
}

fn info(name: &str, busy: bool, rounds: u64, ticked: bool) -> Option<WorkInfo> {
    Some(WorkInfo {
        name: name.to_owned(),
        busy,
        rounds,
        ticked,
    })
}

/// More turns of the scheduler than a settle that nothing holds takes to be over.
async fn turns() {
    for _ in 0..12 {
        tokio::task::yield_now().await;
    }
}

fn counter() -> Arc<AtomicUsize> {
    Arc::new(AtomicUsize::new(0))
}

fn count(counter: &Arc<AtomicUsize>) -> impl FnMut() -> std::future::Ready<()> + Send + 'static {
    let counter = counter.clone();
    move || {
        counter.fetch_add(1, Ordering::SeqCst);
        std::future::ready(())
    }
}

fn read(counter: &Arc<AtomicUsize>) -> usize {
    counter.load(Ordering::SeqCst)
}

/// What a test saw, in order.
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<String>>>);

impl Seen {
    fn push(&self, one: &str) {
        self.0.lock().unwrap().push(one.to_owned());
    }

    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
}

/// A future that is over once `open` is.
fn gate() -> (Arc<tokio::sync::Notify>, Arc<std::sync::atomic::AtomicBool>) {
    (
        Arc::new(tokio::sync::Notify::new()),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
}

async fn wait_open(notify: &tokio::sync::Notify, open: &std::sync::atomic::AtomicBool) {
    loop {
        let told = notify.notified();
        tokio::pin!(told);
        told.as_mut().enable();
        if open.load(Ordering::SeqCst) {
            return;
        }
        told.await;
    }
}

fn set_open(notify: &tokio::sync::Notify, open: &std::sync::atomic::AtomicBool) {
    open.store(true, Ordering::SeqCst);
    notify.notify_waiters();
}

#[tokio::test(flavor = "current_thread")]
async fn runs_a_timer_loop_on_the_clock_after_its_interval_then_every_interval() {
    let (background, clock, scope) = registry();
    let rounds = counter();
    background.every("Sweep", &scope, 5 * MINUTE, First::Interval, count(&rounds));
    clock.advance(4 * MINUTE).await;
    assert_eq!(read(&rounds), 0);
    clock.advance(MINUTE).await;
    assert_eq!(read(&rounds), 1);
    clock.advance(5 * MINUTE).await;
    assert_eq!(read(&rounds), 2);
    assert_eq!(named(&background, "Sweep"), info("Sweep", false, 2, false));
}

#[tokio::test(flavor = "current_thread")]
async fn runs_its_first_round_at_once_or_after_a_wait_of_its_own_where_it_says() {
    let (background, clock, scope) = registry();
    let now = counter();
    let later = counter();
    background.every("Now", &scope, HOUR, First::Now, count(&now));
    background.every(
        "Later",
        &scope,
        HOUR,
        First::After(2 * MINUTE),
        count(&later),
    );
    clock.advance(MINUTE).await;
    assert_eq!((read(&now), read(&later)), (1, 0));
    clock.advance(MINUTE).await;
    assert_eq!((read(&now), read(&later)), (1, 1));
    clock.advance(HOUR).await;
    assert_eq!((read(&now), read(&later)), (2, 2));
}

#[tokio::test(flavor = "current_thread")]
async fn ends_a_timer_loop_whose_round_fails_with_its_failure_and_knows_it_no_more() {
    let (background, _clock, scope) = registry();
    let broken = background.every("Broken", &scope, MINUTE, First::Now, || async {
        Err::<(), _>("unreadable")
    });
    assert_eq!(broken.join().await, Exit::Done(Err("unreadable")));
    assert_eq!(named(&background, "Broken"), None);
}

#[tokio::test(flavor = "current_thread")]
async fn stops_work_with_the_scope_it_was_started_in() {
    let (background, _clock, _scope) = registry();
    let own = Scope::new();
    let given = Scope::new();
    let own_work = background.run("Own", &own, |_| std::future::pending::<()>());
    let kept = background.run("Kept", &given, |_| std::future::pending::<()>());
    own.close().await;
    assert!(own_work.join().await.is_interrupted(), "its scope closed");
    let names: Vec<String> = background
        .running()
        .into_iter()
        .map(|work| work.name)
        .collect();
    assert_eq!(names, ["Kept"]);
    given.close().await;
    assert!(kept.join().await.is_interrupted());
    assert_eq!(background.running(), []);
}

#[tokio::test(flavor = "current_thread")]
async fn says_a_tick_for_work_it_doesnt_know() {
    let (background, _clock, _scope) = registry();
    assert_eq!(
        background.tick("Nothing").await,
        Err(TickError::NoSuchWork(
            "No background work is named Nothing.".to_owned()
        ))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn runs_a_timer_loops_next_round_now_on_a_tick_and_sleeps_its_whole_interval_after_it() {
    let (background, clock, scope) = registry();
    let rounds = counter();
    background.every("Sweep", &scope, HOUR, First::Interval, count(&rounds));
    background.tick("Sweep").await.unwrap();
    assert_eq!(read(&rounds), 1);
    background.tick("Sweep").await.unwrap();
    assert_eq!(read(&rounds), 2);
    // The tick is spent: the next round comes an interval after the last.
    clock.advance(59 * MINUTE).await;
    assert_eq!(read(&rounds), 2);
    clock.advance(MINUTE).await;
    assert_eq!(read(&rounds), 3);
}

#[tokio::test(flavor = "current_thread")]
async fn waits_for_a_round_under_way_then_runs_the_one_a_tick_asked_for_meanwhile() {
    let (background, _clock, scope) = registry();
    let (notify, open) = gate();
    let rounds = counter();
    {
        let (notify, open, rounds) = (notify.clone(), open.clone(), rounds.clone());
        background.every("Held", &scope, HOUR, First::Now, move || {
            let (notify, open, rounds) = (notify.clone(), open.clone(), rounds.clone());
            async move {
                if rounds.fetch_add(1, Ordering::SeqCst) == 0 {
                    wait_open(&notify, &open).await;
                }
            }
        });
    }
    let settling = {
        let background = background.clone();
        aside(async move { background.settled().await })
    };
    let ticking = {
        let background = background.clone();
        aside(async move { background.tick("Held").await })
    };
    tokio::task::yield_now().await;
    assert_eq!(named(&background, "Held"), info("Held", true, 0, true));
    assert!(!settling.is_finished(), "a round is under way");
    set_open(&notify, &open);
    assert_eq!(ticking.join().await, Exit::Done(Ok(())));
    // Settled: the forks of this test are gone with their tasks.
    background.settled().await;
    assert_eq!(read(&rounds), 2);
    assert_eq!(named(&background, "Held"), info("Held", false, 2, false));
}

#[tokio::test(flavor = "current_thread")]
async fn marks_the_rounds_of_a_loop_that_waits_on_something_else_and_cuts_its_sleep_short_on_a_tick()
 {
    let (background, _clock, scope) = registry();
    let seen = Seen::default();
    {
        let seen = seen.clone();
        background.run("Listening", &scope, move |looping| async move {
            loop {
                looping.sleep(HOUR).await;
                looping.round(async { seen.push("looked") }).await;
            }
        });
    }
    background.settled().await;
    assert!(seen.all().is_empty());
    background.tick("Listening").await.unwrap();
    assert_eq!(seen.all(), ["looked"]);
    assert_eq!(
        named(&background, "Listening").map(|work| work.rounds),
        Some(1)
    );
}

#[tokio::test(flavor = "current_thread")]
async fn waits_for_the_gathering_a_woken_loops_round_begins_with_which_a_tick_cuts_short() {
    let (background, _clock, scope) = registry();
    let wake = Queue::<()>::unbounded();
    let seen = Seen::default();
    {
        let (wake, seen) = (wake.clone(), seen.clone());
        background.run("Woken", &scope, move |looping| async move {
            loop {
                let _ = wake.take().await;
                looping
                    .round(async {
                        looping.sleep(5 * MINUTE).await;
                        seen.push("gathered");
                    })
                    .await;
            }
        });
    }
    wake.offer(());
    let settling = {
        let background = background.clone();
        aside(async move { background.settled().await })
    };
    // As many turns as a settle not held by the round would take to be over, and more.
    turns().await;
    assert!(!settling.is_finished(), "the round gathers");
    background.tick("Woken").await.unwrap();
    assert_eq!(settling.join().await, Exit::Done(()));
    assert_eq!(seen.all(), ["gathered"]);
}

#[tokio::test(flavor = "current_thread")]
async fn never_finds_a_loop_settled_while_work_waits_in_a_queue_it_takes_from_or_is_taken_and_not_yet_in_its_round()
 {
    let (background, _clock, scope) = registry();
    let work = Queue::<String>::unbounded();
    let wakes = Queue::<()>::sliding(1);
    let seen = Seen::default();
    // A round takes some turns of the scheduler, as one that reads the store does: what is offered meanwhile waits.
    {
        let (work, seen) = (work.clone(), seen.clone());
        background.run("Taking", &scope, move |looping| async move {
            loop {
                let Ok(one) = looping.take(&work).await else {
                    return;
                };
                looping
                    .round(async {
                        turns().await;
                        seen.push(&one);
                    })
                    .await;
            }
        });
    }
    // As a loop woken by its queue or its time, whichever comes first.
    {
        let (wakes, seen) = (wakes.clone(), seen.clone());
        background.run("Woken", &scope, move |looping| async move {
            loop {
                let Ok(woken) = looping.take_within(&wakes, HOUR).await else {
                    return;
                };
                looping
                    .round(async {
                        if woken.is_some() {
                            turns().await;
                            seen.push("woken");
                        }
                    })
                    .await;
            }
        });
    }
    // Offered before either loop has begun: settled only once each has done all of it.
    work.offer_all(["a", "b", "c"].map(String::from));
    wakes.offer(());
    background.settled().await;
    let taken: Vec<String> = seen
        .all()
        .into_iter()
        .filter(|one| one != "woken")
        .collect();
    assert_eq!(taken, ["a", "b", "c"]);
    assert!(seen.all().contains(&"woken".to_owned()));
    // Offered while they wait: the same.
    seen.clear();
    work.offer_all(["d", "e"].map(String::from));
    wakes.offer(());
    background.settled().await;
    let mut all = seen.all();
    all.sort();
    assert_eq!(all, ["d", "e", "woken"]);
    assert_eq!(
        named(&background, "Taking").map(|work| work.rounds),
        Some(5)
    );
    // Nothing waits: settled at once, the timer loop still asleep.
    background.settled().await;
    assert_eq!(named(&background, "Woken").map(|work| work.rounds), Some(2));
}

#[tokio::test(flavor = "current_thread")]
async fn holds_a_loop_from_the_moment_the_record_grows_to_the_end_of_the_round_it_starts_however_late_it_begins()
 {
    let (background, _clock, scope) = registry();
    // A feed as the ledger gives a listener: one wake, however much grew since it was last taken.
    let feed = Queue::<()>::sliding(1);
    let unseen = Queue::<()>::sliding(1);
    let seen = Seen::default();
    {
        let (feed, seen) = (feed.clone(), seen.clone());
        background.run("Listening", &scope, move |looping| async move {
            while looping.listen(&feed).await.is_ok() {
                looping.round(async { seen.push("read") }).await;
            }
        });
    }
    // Woken past the registry, as loops were: idle to it until the round begins.
    {
        let (unseen, seen) = (unseen.clone(), seen.clone());
        background.run("Past", &scope, move |looping| async move {
            while unseen.take().await.is_ok() {
                looping.round(async { seen.push("past") }).await;
            }
        });
    }
    background.settled().await;
    // Each round begins some turns of the scheduler after what woke it, as on a busy machine.
    let _late = background.late(12);
    unseen.offer(());
    background.settled().await;
    assert!(
        seen.all().is_empty(),
        "settled before the round its wake started"
    );
    turns().await;
    background.settled().await;
    assert_eq!(seen.all(), ["past"]);
    feed.offer(());
    background.settled().await;
    assert_eq!(seen.all(), ["past", "read"]);
    assert_eq!(
        named(&background, "Listening").map(|work| work.rounds),
        Some(1)
    );
}

#[tokio::test(flavor = "current_thread")]
async fn holds_a_loop_whose_first_round_comes_before_it_listens_from_what_grows_the_record_during_that_round()
 {
    let (background, _clock, scope) = registry();
    let feed = Queue::<()>::sliding(1);
    let rounds = counter();
    {
        let (feed, rounds) = (feed.clone(), rounds.clone());
        background.run("Reading", &scope, move |looping| async move {
            looping.claim(&feed);
            let mut first = true;
            loop {
                if !first && looping.listen(&feed).await.is_err() {
                    return;
                }
                first = false;
                // The record grows while it reads, as a commit beside it does.
                looping
                    .round(async {
                        if rounds.fetch_add(1, Ordering::SeqCst) == 0 {
                            feed.offer(());
                        }
                    })
                    .await;
            }
        });
    }
    background.settled().await;
    assert_eq!(read(&rounds), 2);
}

#[tokio::test(flavor = "current_thread")]
async fn is_settled_while_it_waits_out_a_back_off_though_the_record_grows_and_goes_on_once_a_tick_ends_it()
 {
    let (background, _clock, scope) = registry();
    let feed = Queue::<()>::sliding(1);
    let rounds = counter();
    {
        let (feed, rounds) = (feed.clone(), rounds.clone());
        background.run("Backing off", &scope, move |looping| async move {
            while looping.listen(&feed).await.is_ok() {
                let done = looping
                    .round(async {
                        if rounds.fetch_add(1, Ordering::SeqCst) == 0 {
                            Err("unreadable")
                        } else {
                            Ok(())
                        }
                    })
                    .await;
                if done.is_err() {
                    looping.rest(HOUR).await;
                }
            }
        });
    }
    feed.offer(());
    background.settled().await;
    assert_eq!(read(&rounds), 1);
    // It grows while the loop waits out its back-off: nothing is under way until it is over.
    feed.offer(());
    let settling = {
        let background = background.clone();
        aside(async move { background.settled().await })
    };
    turns().await;
    assert!(settling.is_finished(), "settled while it rests");
    background.tick("Backing off").await.unwrap();
    assert_eq!(read(&rounds), 2);
}

#[tokio::test(flavor = "current_thread")]
async fn is_settled_while_a_round_waits_outside_the_runtime_and_under_way_again_as_that_is_over() {
    let (background, _clock, scope) = registry();
    let (wake, outside) = (Queue::<()>::sliding(1), Queue::<()>::unbounded());
    let rounds = counter();
    {
        let (wake, outside, rounds) = (wake.clone(), outside.clone(), rounds.clone());
        background.run("Asking", &scope, move |looping| async move {
            while looping.take(&wake).await.is_ok() {
                let asking = async {
                    turns().await;
                    let _ = looping.outside(outside.take()).await;
                    turns().await;
                    rounds.fetch_add(1, Ordering::SeqCst);
                };
                looping.round(asking).await;
            }
        });
    }
    wake.offer(());
    background.settled().await;
    assert_eq!(read(&rounds), 0);
    // Woken as it waits: it is still nothing of the runtime's.
    wake.offer(());
    background.settled().await;
    assert_eq!(read(&rounds), 0);
    outside.offer(());
    outside.offer(());
    turns().await;
    background.settled().await;
    assert_eq!(read(&rounds), 2);
}

#[tokio::test(flavor = "current_thread")]
async fn is_under_way_all_through_a_wait_for_what_is_there_already() {
    let (background, _clock, scope) = registry();
    let wake = Queue::<()>::sliding(1);
    let at_rest = counter();
    {
        let (wake, at_rest, registry) = (wake.clone(), at_rest.clone(), background.clone());
        background.run("Asking", &scope, move |looping| async move {
            while looping.take(&wake).await.is_ok() {
                // On another thread, whoever waits for the runtime to settle could look just then.
                let looks = async {
                    let running = registry.running();
                    if running.iter().any(|work| !work.busy) {
                        at_rest.fetch_add(1, Ordering::SeqCst);
                    }
                };
                looping.round(looping.outside(looks)).await;
            }
        });
    }
    wake.offer(());
    background.settled().await;
    assert_eq!(read(&at_rest), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn handles_each_event_it_hears_in_a_round_of_its_own_in_order_from_the_moment_it_is_offered()
{
    let (background, _clock, scope) = registry();
    let events = Queue::<String>::unbounded();
    let seen = Seen::default();
    // A round takes some turns of the scheduler, as one that reads the store does: what is offered meanwhile waits.
    let hearing = {
        let (events, seen) = (events.clone(), seen.clone());
        background.run("Hearing", &scope, move |looping| async move {
            looping
                .stream(&events, |event| {
                    let seen = seen.clone();
                    async move {
                        if event == "unreadable" {
                            return Err(event);
                        }
                        turns().await;
                        seen.push(&event);
                        Ok(())
                    }
                })
                .await
        })
    };
    let _late = background.late(12);
    events.offer_all(["a", "b"].map(String::from));
    background.settled().await;
    assert_eq!(seen.all(), ["a", "b"]);
    events.offer("c".to_owned());
    background.settled().await;
    assert_eq!(seen.all(), ["a", "b", "c"]);
    assert_eq!(
        named(&background, "Hearing").map(|work| work.rounds),
        Some(3)
    );
    // One that fails ends the loop with its failure.
    events.offer("unreadable".to_owned());
    assert_eq!(
        hearing.join().await,
        Exit::Done(Some(Err("unreadable".to_owned())))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn waits_for_what_a_round_hands_to_a_task_of_its_own_through_fork_and_knows_it_no_more_once_it_ends()
 {
    let (background, _clock, scope) = registry();
    let (notify, open) = gate();
    {
        let (handing, notify, open) = (background.clone(), notify.clone(), open.clone());
        let handed = Arc::new(Scope::new());
        background.run("Handing", &scope, move |looping| async move {
            looping
                .round(async {
                    handing.fork(
                        "Handed",
                        &handed,
                        async move { wait_open(&notify, &open).await },
                    );
                })
                .await;
            std::future::pending::<()>().await;
        });
    }
    let settling = {
        let background = background.clone();
        aside(async move { background.settled().await })
    };
    turns().await;
    assert_eq!(named(&background, "Handed"), info("Handed", true, 0, false));
    assert!(
        !settling.is_finished(),
        "what the round handed on is under way"
    );
    // Forked once, it has no round to ask for.
    let asked = background.tick("Handed").await.unwrap_err();
    assert!(asked.to_string().contains("forked once"), "{asked}");
    set_open(&notify, &open);
    assert_eq!(settling.join().await, Exit::Done(()));
    assert_eq!(named(&background, "Handed"), None);
}

#[tokio::test(flavor = "current_thread")]
async fn fails_a_tick_as_its_round_failed_or_as_the_loop_ended_before_it() {
    let (background, _clock, scope) = registry();
    background.every("Dies", &scope, HOUR, First::Interval, || async {
        panic!("Out of range");
    });
    assert_eq!(
        background.tick("Dies").await,
        Err(TickError::Died("Out of range".to_owned()))
    );
    background.run("Ends", &scope, |looping| async move {
        looping.sleep(HOUR).await;
        Err::<(), _>("unreadable")
    });
    assert_eq!(
        background.tick("Ends").await,
        Err(TickError::Failed("unreadable".to_owned()))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn knows_only_what_is_started_in_its_own_runtime_work_outside_one_is_the_processs() {
    let scope = Scope::new();
    Background::process().run("Elsewhere", &scope, |_| std::future::pending::<()>());
    let (own, _clock, _scope) = registry();
    assert_eq!(own.running(), []);
    assert!(
        Background::process()
            .running()
            .iter()
            .any(|work| work.name == "Elsewhere")
    );
    scope.close().await;
}

// What the Rust registry adds to the TypeScript's: a stepped clock's move is work under way until the rounds it made
// due have run, and settle never misses what a multi-threaded scheduler runs beside it.

#[tokio::test(flavor = "current_thread")]
async fn settles_only_once_the_rounds_a_move_of_the_clock_made_due_have_run() {
    let (background, clock, scope) = registry();
    let rounds = counter();
    background.every("Sweep", &scope, MINUTE, First::Interval, count(&rounds));
    background.settled().await;
    // Moved without letting anything run: the sleep's end has come, though the loop hasn't run since.
    clock.advance_to(60_000).await;
    background.settled().await;
    assert_eq!(read(&rounds), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn settles_on_many_threads_only_once_every_offer_is_handled() {
    let (background, _clock, scope) = registry();
    let handled = counter();
    let queues: Vec<Queue<usize>> = (0..8).map(|_| Queue::unbounded()).collect();
    for (at, queue) in queues.iter().enumerate() {
        let (queue, handled) = (queue.clone(), handled.clone());
        background.run(&format!("Worker {at}"), &scope, move |looping| async move {
            looping
                .stream(&queue, |_| {
                    let handled = handled.clone();
                    async move {
                        tokio::task::yield_now().await;
                        handled.fetch_add(1, Ordering::SeqCst);
                    }
                })
                .await
        });
    }
    for round in 1..=50 {
        for queue in &queues {
            queue.offer(round);
        }
        background.settled().await;
        assert_eq!(read(&handled), round * queues.len());
    }
    scope.close().await;
    assert_eq!(background.running(), []);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn settles_on_many_threads_only_once_a_loop_that_begins_has_said_what_wakes_it() {
    let (background, _clock, scope) = registry();
    let handled = counter();
    let queue = Queue::unbounded();
    queue.offer(());
    let (begun, begins) = std::sync::mpsc::channel();
    background.run("Slow to begin", &scope, {
        let (queue, handled) = (queue.clone(), handled.clone());
        move |looping| async move {
            // Its thread held in its first step, before it says the queue is its own, while the test's settles.
            begun.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            looping.stream(&queue, |()| count(&handled)()).await
        }
    });
    tokio::task::spawn_blocking(move || begins.recv())
        .await
        .unwrap()
        .unwrap();
    background.settled().await;
    assert_eq!(read(&handled), 1);
}

/// On threads of its own, a loop is between its round and the sleep after it, or a sleep and its round, as others look.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_loop_on_a_timer_has_had_each_round_that_was_due_once_all_is_settled() {
    const LOOKS: Duration = Duration::from_secs(30);
    let (background, clock, scope) = registry();
    let rounds = Arc::new(AtomicUsize::new(0));
    background.every("looks", &scope, LOOKS, First::Interval, count(&rounds));
    background.settled().await;
    for round in 1..=5000 {
        clock.advance(LOOKS).await;
        background.settled().await;
        assert_eq!(read(&rounds), round);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_loop_may_itself_wait_for_the_rest_to_settle_between_its_rounds() {
    let (background, _, scope) = registry();
    let asks = background.clone();
    let asked = background.run("asks", &scope, move |_| async move {
        asks.settled().await;
        tokio::task::yield_now().await;
        asks.settled().await;
    });
    let over = tokio::time::timeout(Duration::from_secs(20), asked.join()).await;
    assert!(over.is_ok());
}

#[tokio::test(start_paused = true)]
async fn finishes_what_has_begun_as_its_scope_closes_but_not_for_ever_and_begins_nothing_after() {
    let (background, _, scope) = registry();
    let (begun, on) = (Arc::new(Latch::default()), Arc::new(Latch::default()));
    let work = {
        let (begun, on) = (begun.clone(), on.clone());
        background.finish("spends", &scope, async move {
            begun.open();
            on.wait().await;
            "kept"
        })
    };
    let stuck = background.finish("stuck", &scope, std::future::pending::<()>());
    begun.wait().await;
    let began = tokio::time::Instant::now();
    let letting = async {
        tokio::time::sleep(Duration::from_secs(5)).await;
        on.open();
        work.join().await
    };
    let (done, ()) = tokio::join!(letting, scope.close());
    assert_eq!(done.done(), Some("kept"));
    assert_eq!(began.elapsed().as_secs(), FINISHES_WITHIN.as_secs());
    assert!(matches!(stuck.join().await, Exit::Interrupted));
    let late = background.finish("late", &scope, async { "begun" });
    assert!(matches!(late.join().await, Exit::Interrupted));
}
