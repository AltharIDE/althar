//! A runtime says when its scheduler ran late, and which of the window's calls took long
//! (packages/runtime/tests/kit/background/lag.test.ts, ported): what holds a thread the window is answered on shows in
//! its log where it happens.

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::background::{
    Background, Exit, Lag, LagOptions, Scope, lag_logged, lag_of, slow_call, watch_lag,
};
use althar_kit::clock::{Clock, SteppedClock, SystemClock};
use support::{aside, field, logged};

#[test]
fn is_on_only_where_the_app_asks_as_a_development_build_does() {
    assert!(lag_logged(Some("1")));
    assert!(!lag_logged(None));
    assert!(!lag_logged(Some("0")));
}

#[test]
fn reads_a_window_in_milliseconds_and_none_as_no_lateness() {
    assert_eq!(
        lag_of(250_000_000.0, 12_340_000.0, 180_000_000.0),
        Lag {
            max_ms: 250.0,
            p99_ms: 180.0,
            mean_ms: 12.3
        }
    );
    assert_eq!(lag_of(0.0, f64::NAN, 0.0).mean_ms, 0.0);
}

#[tokio::test(flavor = "current_thread")]
async fn says_each_window_the_scheduler_ran_late_in_and_nothing_of_one_it_kept_up_in() {
    let (log, _guard) = logged();
    let clock = SteppedClock::new();
    let background = Background::new(clock.shared());
    let scope = Scope::new();
    let windows = Arc::new(Mutex::new(vec![
        Lag {
            max_ms: 40.0,
            p99_ms: 20.0,
            mean_ms: 5.0,
        },
        Lag {
            max_ms: 900.0,
            p99_ms: 600.0,
            mean_ms: 30.0,
        },
    ]));
    watch_lag(
        &background,
        &scope,
        LagOptions {
            every: Duration::from_secs(5),
            read: Some(Box::new(move || {
                let mut windows = windows.lock().unwrap();
                if windows.is_empty() {
                    Lag::default()
                } else {
                    windows.remove(0)
                }
            })),
            ..LagOptions::default()
        },
    );
    clock.advance(Duration::from_secs(5)).await;
    assert!(log.lines().is_empty());
    clock.advance(Duration::from_secs(5)).await;
    assert_eq!(
        log.said(),
        [(
            "Event loop ran late".to_owned(),
            vec![
                field("max_ms", "900.0"),
                field("mean_ms", "30.0"),
                field("p99_ms", "600.0")
            ]
        )]
    );
    assert_eq!(log.lines()[0].level, tracing::Level::WARN);
}

#[tokio::test(flavor = "current_thread")]
async fn watches_the_scheduler_itself_where_no_test_reads_it_until_its_scope_ends() {
    let background = Background::new(SystemClock::shared());
    let scope = Scope::new();
    watch_lag(&background, &scope, LagOptions::default());
    tokio::time::sleep(Duration::from_millis(250)).await;
    let names: Vec<String> = background
        .running()
        .into_iter()
        .map(|work| work.name)
        .collect();
    assert_eq!(names, ["Lag.sample", "Lag.watch"]);
    scope.close().await;
    assert_eq!(background.running(), []);
}

#[tokio::test(flavor = "current_thread")]
async fn is_not_said_of_the_feed_of_changes_whose_reads_wait_for_the_next_by_design() {
    let (log, _guard) = logged();
    let clock = SteppedClock::new();
    let shared = clock.shared();
    let waited = {
        let (shared, sleeping) = (shared.clone(), clock.clone());
        aside(async move {
            slow_call(&shared, "Watch", async move {
                sleeping.sleep(Duration::from_secs(2)).await;
                3
            })
            .await
        })
    };
    clock.advance(Duration::from_secs(2)).await;
    assert_eq!(waited.join().await, Exit::Done(3));
    assert!(log.lines().is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn is_said_with_its_name_and_how_long_it_took_a_quick_one_is_not() {
    let (log, _guard) = logged();
    let clock = SteppedClock::new();
    let shared = clock.shared();
    let quick = slow_call(&shared, "GetBoard", async { 1 }).await;
    let slow = {
        let (shared, sleeping) = (shared.clone(), clock.clone());
        aside(async move {
            slow_call(&shared, "Ship", async move {
                sleeping.sleep(Duration::from_secs(2)).await;
                2
            })
            .await
        })
    };
    clock.advance(Duration::from_secs(2)).await;
    assert_eq!((quick, slow.join().await), (1, Exit::Done(2)));
    assert_eq!(
        log.said(),
        [(
            "Slow call".to_owned(),
            vec![field("call", "Ship"), field("ms", "2000")]
        )]
    );
}
