//! One at a time per key (packages/runtime/tests/kit/background/keyedLock.test.ts, ported).

mod support;

use std::sync::{Arc, Mutex};
use support::aside;

use althar_kit::background::{Exit, KeyedLock};
use tokio::sync::oneshot;

#[tokio::test(flavor = "current_thread")]
async fn runs_one_at_a_time_on_a_key_and_others_on_other_keys_beside_it() {
    let locks = Arc::new(KeyedLock::new());
    let order: Arc<Mutex<Vec<&str>>> = Arc::default();
    let (open, gate) = oneshot::channel::<()>();
    let first = {
        let (locks, order) = (locks.clone(), order.clone());
        aside(async move {
            locks
                .with_lock("a", async {
                    let _ = gate.await;
                    order.lock().unwrap().push("a1");
                })
                .await;
        })
    };
    tokio::task::yield_now().await;
    let second = {
        let (locks, order) = (locks.clone(), order.clone());
        aside(async move {
            locks
                .with_lock("a", async { order.lock().unwrap().push("a2") })
                .await;
        })
    };
    locks
        .with_lock("b", async { order.lock().unwrap().push("b") })
        .await;
    assert_eq!(*order.lock().unwrap(), ["b"]);
    open.send(()).unwrap();
    assert_eq!(first.join().await, Exit::Done(()));
    assert_eq!(second.join().await, Exit::Done(()));
    assert_eq!(*order.lock().unwrap(), ["b", "a1", "a2"]);
}

#[tokio::test(flavor = "current_thread")]
async fn keeps_no_lock_for_a_key_once_nothing_holds_or_waits_on_it() {
    let locks = KeyedLock::new();
    for i in 0..100 {
        locks.with_lock(&format!("task-{i}"), async {}).await;
    }
    assert_eq!(locks.size(), 0);
    let failed: Result<(), &str> = locks.with_lock("failing", async { Err("no") }).await;
    assert!(failed.is_err());
    assert_eq!(locks.size(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn lets_go_of_a_key_whose_waiter_is_interrupted() {
    let locks = Arc::new(KeyedLock::new());
    let (open, gate) = oneshot::channel::<()>();
    let holder = {
        let locks = locks.clone();
        aside(async move {
            locks
                .with_lock("a", async {
                    let _ = gate.await;
                })
                .await;
        })
    };
    tokio::task::yield_now().await;
    let waiter = {
        let locks = locks.clone();
        aside(async move { locks.with_lock("a", async {}).await })
    };
    tokio::task::yield_now().await;
    waiter.interrupt();
    assert!(waiter.join().await.is_interrupted());
    assert_eq!(locks.size(), 1);
    open.send(()).unwrap();
    assert_eq!(holder.join().await, Exit::Done(()));
    assert_eq!(locks.size(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn does_nothing_on_a_key_that_is_held_where_it_was_to_be_free() {
    let locks = KeyedLock::new();
    let within = locks.with_lock("a", async {
        let held = locks.if_free("a", async { "ran" }).await;
        (held, locks.if_free("b", async { "ran" }).await)
    });
    assert_eq!(within.await, (None, Some("ran")));
    assert_eq!(locks.if_free("a", async { "ran" }).await, Some("ran"));
    assert_eq!(locks.size(), 0);
}
