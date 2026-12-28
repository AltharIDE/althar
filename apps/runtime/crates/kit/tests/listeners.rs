//! What a loop hears, each listener with a queue of its own (packages/runtime/tests/kit/background/listeners.test.ts,
//! ported): what is said waits in every queue from the step that says it, where the registry of background work sees
//! it, until its loop takes it.

mod support;

use std::sync::{Arc, Mutex};
use support::aside;

use althar_kit::background::{Closed, Exit, Listeners, Listening};

#[tokio::test(flavor = "current_thread")]
async fn waits_in_each_listeners_queue_from_the_step_that_says_it_in_the_order_said_from_the_moment_it_listens()
 {
    let heard = Listeners::<String>::new();
    heard.tell("before".to_owned());
    let first = heard.listen();
    let second = heard.listen();
    heard.tell("a".to_owned());
    // In the queue already: nothing had to run to put it there.
    assert_eq!(first.len(), 1);
    heard.tell("b".to_owned());
    assert_eq!(first.clear(), ["a", "b"]);
    assert_eq!(second.clear(), ["a", "b"]);
}

#[tokio::test(flavor = "current_thread")]
async fn tells_only_those_listening_as_it_is_said_though_one_it_wakes_listens_anew_there_and_then()
{
    let heard = Listeners::<String>::new();
    let first = heard.listen();
    let later: Arc<Mutex<Vec<Listening<String>>>> = Arc::default();
    // Woken by what is said, it runs at once, and listens again.
    let woken = {
        let (heard, later, first_queue) = (heard.clone(), later.clone(), (*first).clone());
        aside(async move {
            let _ = first_queue.take().await;
            later.lock().unwrap().push(heard.listen());
        })
    };
    tokio::task::yield_now().await;
    heard.tell("a".to_owned());
    assert_eq!(woken.join().await, Exit::Done(()));
    assert!(
        later.lock().unwrap()[0].clear().is_empty(),
        "what woke it came before it listened"
    );
    heard.tell("b".to_owned());
    assert_eq!(later.lock().unwrap()[0].clear(), ["b"]);
    drop(first);
}

#[tokio::test(flavor = "current_thread")]
async fn tells_a_listener_nothing_once_it_is_dropped_and_ends_what_takes_from_its_queue() {
    let heard = Listeners::<String>::new();
    let gone = heard.listen();
    let queue = (*gone).clone();
    let taking = {
        let queue = queue.clone();
        aside(async move { queue.take().await })
    };
    tokio::task::yield_now().await;
    drop(gone);
    assert_eq!(taking.join().await, Exit::Done(Err(Closed)));
    heard.tell("after".to_owned());
    assert_eq!(queue.len(), 0);
    assert_eq!(heard.count(), 0);
}
