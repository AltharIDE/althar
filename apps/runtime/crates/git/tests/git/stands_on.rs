//! What a kept answer stands on besides the store: what it looked at, until when the time it read says the same, and
//! whether it read anything that can't be looked at again, which leaves it unkept
//! (packages/runtime/tests/kit/git/standsOn.test.ts).

use std::convert::Infallible;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_git::stands_on::{Look, LookFailed, Noting, Seen, holds};
use althar_kit::clock::SteppedClock;

use crate::support::folder;

const NOW: i64 = 1_000_000;

fn noting() -> Noting {
    Noting::nowhere(SteppedClock::at(NOW).shared())
}

fn look(key: &str, said: &str) -> Look {
    let now = said.to_owned();
    Look::new(key, said, move || {
        let now = now.clone();
        async move { Ok(now) }
    })
}

fn keys(looks: &[Look]) -> Vec<&str> {
    looks.iter().map(|look| look.key.as_str()).collect()
}

#[tokio::test]
async fn is_what_it_looked_at_and_holds_while_each_says_what_it_said() {
    let head = Arc::new(Mutex::new("a".to_owned()));
    let now = head.clone();
    let moving = Look::new("head", "a", move || {
        let now = now.lock().expect("said").clone();
        async move { Ok(now) }
    });
    let (value, on) = noting()
        .worked_out(async |noting| {
            noting.look(moving);
            noting.look(look("index", "i"));
            Ok::<_, Infallible>(42)
        })
        .await
        .expect("worked out");
    assert_eq!((value, keys(&on.looks)), (42, vec!["head", "index"]));
    assert_eq!((&on.unsure, on.until), (&None, None));
    assert!(holds(&on.looks, &Seen::default()).await);
    *head.lock().expect("said") = "b".to_owned();
    assert!(!holds(&on.looks, &Seen::default()).await);
    assert!(holds(&[], &Seen::default()).await);
}

#[tokio::test]
async fn looks_at_each_thing_once_a_read_and_holds_nowhere_where_a_look_fails() {
    let looked = Arc::new(AtomicUsize::new(0));
    let count = looked.clone();
    let counted = Look::new("head", "a", move || {
        count.fetch_add(1, Ordering::SeqCst);
        async { Ok("a".to_owned()) }
    });
    let seen = Seen::default();
    assert!(holds(&[counted.clone(), counted.clone()], &seen).await);
    assert!(holds(&[counted], &seen).await);
    assert_eq!(looked.load(Ordering::SeqCst), 1);
    let failing = Look::new("gone", "a", || async { Err(LookFailed) });
    assert!(!holds(&[failing], &Seen::default()).await);
}

#[tokio::test]
async fn is_unsure_and_says_why_first_where_it_read_what_it_cant_look_at_again() {
    let (_, on) = noting()
        .worked_out(async |noting| {
            noting.unsure("git log");
            noting.unsure("git diff");
            Ok::<_, Infallible>(())
        })
        .await
        .expect("worked out");
    assert_eq!(on.unsure.as_deref(), Some("git log"));
    // What is worked out unnoted, under a key of its own, notes nothing.
    let (_, quiet) = noting()
        .worked_out(async |noting| {
            let quietly = noting.unnoted();
            quietly.unsure("git log");
            quietly.look(look("head", "a"));
            Ok::<_, Infallible>(())
        })
        .await
        .expect("worked out");
    assert_eq!((quiet.unsure, quiet.looks.len()), (None, 0));
    // Outside any answer, nothing is noted, and nothing fails.
    noting().unsure("git log");
    noting().look(look("head", "a"));
}

#[tokio::test]
async fn reads_the_time_unsure_unless_a_rule_says_when_what_it_decided_changes() {
    let since = NOW - 1_000;
    let minute = Duration::from_secs(60);
    let read = async |read: fn(&Noting) -> i64| {
        let work = async |noting: Noting| Ok::<_, Infallible>(read(&noting));
        noting().worked_out(work).await.expect("worked out")
    };
    // A rule that holds for a minute from a second ago: it holds until then.
    let (now, on) = noting()
        .worked_out(async |noting| Ok::<_, Infallible>(noting.now_for(Some(since), minute)))
        .await
        .expect("worked out");
    assert_eq!((now, on.unsure), (NOW, None));
    assert_eq!(on.until, Some(since + 60_000));
    // Of several, the first to come; one already past says nothing.
    let (_, several) = read(|noting| noting.now_until([NOW + 5_000, NOW + 2_000, NOW - 1])).await;
    assert_eq!(several.until, Some(NOW + 2_000));
    let (_, none) = read(|noting| noting.now_for(None, Duration::from_secs(60))).await;
    assert_eq!(none.until, None);
    // Read straight from the clock, nothing says when it changes: not kept.
    let (_, straight) = read(|noting| noting.clock().now_millis()).await;
    assert_eq!(straight.unsure.as_deref(), Some("the time"));
    // Read aside it isn't the answer's, and nor is a wait.
    let (_, aside) = read(Noting::time_aside).await;
    assert_eq!(aside.unsure, None);
    let (_, slept) = noting()
        .worked_out(async |noting| {
            noting.clock().sleep(Duration::ZERO).await;
            Ok::<_, Infallible>(())
        })
        .await
        .expect("worked out");
    assert_eq!(slept.unsure, None);
}

#[tokio::test]
async fn is_noted_in_the_answer_worked_out_around_it_but_where_it_fails() {
    let (_, outer) = noting()
        .worked_out(async |noting| {
            noting.look(look("outer", "o"));
            let (_, inner) = noting
                .worked_out(async |noting| {
                    noting.look(look("inner", "i"));
                    noting.now_until([NOW + 10]);
                    Ok::<_, Infallible>(())
                })
                .await?;
            assert_eq!(keys(&inner.looks), ["inner"]);
            noting.unsure("git status");
            let failed = noting
                .worked_out(async |noting| {
                    noting.look(look("failed", "f"));
                    Err::<(), _>("no")
                })
                .await;
            assert_eq!(failed.err(), Some("no"));
            Ok::<_, Infallible>(())
        })
        .await
        .expect("worked out");
    assert_eq!(keys(&outer.looks), ["outer", "inner"]);
    assert_eq!(outer.unsure.as_deref(), Some("git status"));
    assert_eq!(outer.until, Some(NOW + 10));
}

#[tokio::test]
async fn whether_a_path_is_there_holds_while_it_stays_so() {
    let place = folder();
    let path = place.join("there");
    fs::create_dir(&path).expect("a folder");
    let there = async || {
        let path = path.clone();
        let work = async |noting: Noting| Ok::<_, Infallible>(noting.there(&path).await);
        noting().worked_out(work).await.expect("worked out")
    };
    let (here, on) = there().await;
    assert!(here);
    assert!(holds(&on.looks, &Seen::default()).await);
    fs::remove_dir(&path).expect("removed");
    assert!(!holds(&on.looks, &Seen::default()).await);
    assert!(!there().await.0);
}
