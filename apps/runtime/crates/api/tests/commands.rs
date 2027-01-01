//! Commands taken once each (packages/runtime/tests/api/clients/apiCommands.test.ts), and the digest their receipts are
//! told apart by, held to the TypeScript's.

// A test's own callers, which end with it.
#![allow(clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use althar_domain::{MovePolicy, SeededRandom};
use althar_kit::background::{Background, Scope};
use althar_kit::clock::SystemClock;
use althar_record::{Ledger, Making, Options, Store, set, sql};
use althar_rt_api::ApiCommands;
use althar_rt_api::commands::{Gives, Request, request_digest};
use althar_wire::generated::{ApiError, ClientIdentity, ClientRole};
use althar_wire::server::{Answering, Failure};
use serde_json::{Value, json};
use tokio::sync::Notify;

const AT: &str = "2026-12-01T09:00:00.000Z";

struct Home {
    commands: Arc<ApiCommands>,
    ledger: Ledger,
    scope: Scope,
}

/// The `launch`th launch over a profile at `file`, made there where there is none.
async fn home(file: &Path, launch: u32) -> Home {
    let store = Store::open(Options::file(file)).unwrap();
    let making = Making::random_by(
        Arc::new(|| 1_796_126_400_000),
        MovePolicy::refusing(),
        SeededRandom::new(1),
    );
    let ledger = Ledger::new(store, making, || {});
    let launch_id = format!("rt_{launch:032}");
    let id = launch_id.clone();
    let made = ledger.write(None, move |writing| {
        if launch == 1 {
            let (device, person) = (format!("dev_{:032}", 1), format!("act_{:032}", 1));
            writing.insert(&set!("devices"; "id" => device.clone(), "name" => "Mac".to_owned(), "created_at" => AT.to_owned()))?;
            writing.insert(&set!("actors"; "id" => person.clone(), "kind" => "person".to_owned(), "display_name" => "You".to_owned(), "created_at" => AT.to_owned()))?;
            writing.insert(&set!("runtime_workspaces"; "singleton" => 1, "id" => format!("home_{:032}", 1), "device_id" => device, "person_id" => person, "created_at" => AT.to_owned()))?;
        }
        writing.insert(&set!("runtime_instances"; "id" => id, "device_id" => format!("dev_{:032}", 1), "pid" => 1, "app_version" => "test".to_owned(), "started_at" => AT.to_owned()))
    });
    made.await.unwrap();
    let (background, scope) = (Background::new(SystemClock::shared()), Scope::new());
    let commands = ApiCommands::begin(ledger.clone(), background, scope.child(), launch_id).await;
    Home {
        commands: Arc::new(commands.unwrap()),
        ledger,
        scope,
    }
}

fn identity(role: ClientRole) -> ClientIdentity {
    ClientIdentity {
        workspace_id: format!("home_{:032}", 1),
        actor_id: format!("act_{:032}", 1),
        device_id: format!("dev_{:032}", 1),
        role,
        extra: Default::default(),
    }
}

fn id(number: u32) -> String {
    format!("cmd_{number:032}")
}

fn request(
    method: &'static str,
    payload: Value,
    work: impl FnOnce() -> Answering + Send + 'static,
) -> Request {
    Request {
        identity: identity(ClientRole::Window),
        method,
        command_id: payload["commandId"].as_str().unwrap_or_default().to_owned(),
        payload,
        gives: Gives::Fields(&["id"]),
        approval: None,
        work: Box::new(work),
    }
}

/// What a command that answers at once does.
fn says(answer: Value) -> impl FnOnce() -> Answering + Send + 'static {
    move || Box::pin(async move { Ok(answer) })
}

/// What a command taken before never does again.
fn never() -> Answering {
    panic!("done again")
}

async fn refused(home: &Home, request: Request) -> Box<ApiError> {
    match home.commands.execute(request).await {
        Err(Failure::Fail(error)) => error,
        other => panic!("not refused: {:?}", other.ok()),
    }
}

async fn reason(home: &Home, request: Request) -> String {
    refused(home, request).await.reason
}

#[test]
fn digests_a_request_as_the_typescript_does() {
    let kept = include_str!("vectors/requestDigests.json");
    let cases: Vec<Value> = serde_json::from_str(kept).unwrap();
    assert!(cases.len() >= 40);
    for case in cases {
        let input = &case["input"];
        let identity: ClientIdentity = serde_json::from_value(input["identity"].clone()).unwrap();
        let method = input["method"].as_str().unwrap();
        let digest = request_digest(method, &identity, &input["payload"]);
        assert_eq!(digest, case["output"], "{}", case["name"]);
    }
}

#[tokio::test]
async fn refuses_a_bad_id_before_anything_is_done() {
    let folder = tempfile::tempdir().unwrap();
    let home = home(&folder.path().join("a.sqlite"), 1).await;
    for id in [
        json!("not-a-command"),
        json!(null),
        json!(format!("cmd_{}", "A".repeat(32))),
    ] {
        let asked = request("Publish", json!({ "commandId": id }), never);
        assert_eq!(reason(&home, asked).await, "InvalidCommand");
    }
}

#[tokio::test]
async fn does_one_id_once_and_refuses_it_with_anything_else() {
    let folder = tempfile::tempdir().unwrap();
    let home = home(&folder.path().join("a.sqlite"), 1).await;
    let (entered, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let count = Arc::new(AtomicUsize::new(0));
    let (enter, wait, counted) = (entered.clone(), release.clone(), count.clone());
    let payload = json!({ "commandId": id(1), "b": 2, "a": 1 });
    let first = tokio::spawn({
        let (commands, payload) = (home.commands.clone(), payload.clone());
        async move {
            let asked = request("Make", payload, move || {
                Box::pin(async move {
                    counted.fetch_add(1, Ordering::SeqCst);
                    enter.notify_one();
                    wait.notified().await;
                    Ok(json!({ "id": "kept" }))
                })
            });
            commands.execute(asked).await.ok()
        }
    });
    entered.notified().await;
    let retry = tokio::spawn({
        let (commands, payload) = (home.commands.clone(), payload.clone());
        async move { (commands.execute(request("Make", payload, never)).await).ok() }
    });
    let reused = "CommandIdReused";
    let other = request("Other", payload.clone(), never);
    assert_eq!(reason(&home, other).await, reused);
    let changed = json!({ "commandId": id(1), "a": 3 });
    let changed = request("Make", changed, never);
    assert_eq!(reason(&home, changed).await, reused);
    let socket = Request {
        identity: identity(ClientRole::Socket),
        ..request("Make", payload.clone(), never)
    };
    assert_eq!(reason(&home, socket).await, reused);
    release.notify_one();
    let kept = Some(json!({ "id": "kept" }));
    assert_eq!(first.await.unwrap(), kept);
    assert_eq!(retry.await.unwrap(), kept);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn goes_on_once_its_caller_is_gone() {
    let folder = tempfile::tempdir().unwrap();
    let home = home(&folder.path().join("a.sqlite"), 1).await;
    let (entered, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let (enter, wait) = (entered.clone(), release.clone());
    let payload = json!({ "commandId": id(1) });
    let gone = tokio::spawn({
        let (commands, payload) = (home.commands.clone(), payload.clone());
        async move {
            let asked = request("Merge", payload, move || {
                Box::pin(async move {
                    enter.notify_one();
                    wait.notified().await;
                    Ok(json!("merged"))
                })
            });
            commands.execute(asked).await.ok()
        }
    });
    entered.notified().await;
    gone.abort();
    let _ = gone.await;
    release.notify_one();
    let asked = home.commands.execute(request("Merge", payload, never));
    assert_eq!(asked.await.ok(), Some(json!("merged")));
}

#[tokio::test]
async fn keeps_a_refusal_and_drops_a_code_it_does_not_know() {
    let folder = tempfile::tempdir().unwrap();
    let home = home(&folder.path().join("a.sqlite"), 1).await;
    let payload = json!({ "commandId": id(1) });
    let asked = request("Refuse", payload.clone(), || {
        Box::pin(async { Err(ApiError::new("ChangedSinceSeen", "Read it again.").into()) })
    });
    assert_eq!(refused(&home, asked).await.message, "Read it again.");
    let again = refused(&home, request("Refuse", payload.clone(), never)).await;
    assert_eq!(again.reason, "ChangedSinceSeen");
    // As a newer runtime kept it.
    let newer = json!({ "_tag": "ApiError", "reason": "PollClosed", "message": "That poll is closed.", "code": { "_tag": "PollClosed", "poll": "p1" } });
    let written = home.ledger.write(None, move |writing| {
        writing.run(
            sql!("UPDATE api_commands SET error = ?1"),
            [newer.to_string()],
        )
    });
    written.await.unwrap();
    let replayed = refused(&home, request("Refuse", payload, never)).await;
    assert_eq!(
        serde_json::to_value(&replayed).unwrap(),
        json!({ "_tag": "ApiError", "reason": "PollClosed", "message": "That poll is closed." })
    );
}

#[tokio::test]
async fn has_room_for_sixteen_of_a_device_and_again_once_they_are_over() {
    let folder = tempfile::tempdir().unwrap();
    let home = home(&folder.path().join("a.sqlite"), 1).await;
    let (entered, release) = (
        Arc::new(Notify::new()),
        Arc::new(tokio::sync::Semaphore::new(0)),
    );
    let mut under_way = Vec::new();
    for number in 1..=16 {
        let (commands, enter, wait) = (home.commands.clone(), entered.clone(), release.clone());
        under_way.push(tokio::spawn(async move {
            let asked = request("Wait", json!({ "commandId": id(number) }), move || {
                Box::pin(async move {
                    enter.notify_one();
                    let _ = wait.acquire().await;
                    Ok(json!("done"))
                })
            });
            commands.execute(asked).await.ok()
        }));
        entered.notified().await;
    }
    let full = request("Wait", json!({ "commandId": id(17) }), never);
    assert_eq!(reason(&home, full).await, "CommandCapacity");
    release.add_permits(16);
    for one in under_way {
        assert_eq!(one.await.unwrap(), Some(json!("done")));
    }
    let asked = request("Wait", json!({ "commandId": id(17) }), says(json!("room")));
    let answered = home.commands.execute(asked).await;
    assert_eq!(answered.ok(), Some(json!("room")));
}

#[tokio::test]
async fn answers_the_next_launch_as_the_last_one_did_and_never_does_again_what_it_left() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.sqlite");
    let last = home(&file, 1).await;
    let (done, left) = (json!({ "commandId": id(1) }), json!({ "commandId": id(2) }));
    let asked = request("Publish", done.clone(), says(json!({ "id": "published" })));
    assert!(last.commands.execute(asked).await.is_ok());
    let entered = Arc::new(Notify::new());
    let (commands, enter, payload) = (last.commands.clone(), entered.clone(), left.clone());
    let stranded = tokio::spawn(async move {
        let asked = request("Merge", payload, move || {
            Box::pin(async move {
                enter.notify_one();
                std::future::pending().await
            })
        });
        match commands.execute(asked).await {
            Err(Failure::Fail(error)) => error.reason,
            _ => "answered".to_owned(),
        }
    });
    entered.notified().await;
    last.scope.close().await;
    assert_eq!(stranded.await.unwrap(), "CommandOutcomeUnknown");
    drop(last);
    let next = home(&file, 2).await;
    let again = next.commands.execute(request("Publish", done, never));
    assert_eq!(again.await.ok(), Some(json!({ "id": "published" })));
    let unknown = reason(&next, request("Merge", left, never)).await;
    assert_eq!(unknown, "CommandOutcomeUnknown");
}

/// What it did before it broke nobody knows, so its receipt says so: sent again, it isn't done again, after a restart either.
#[tokio::test]
async fn one_that_panics_is_answered_as_unknown_and_never_done_again() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.sqlite");
    let first = home(&file, 1).await;
    let payload = json!({ "commandId": id(1) });
    let broken = request("Publish", payload.clone(), || {
        Box::pin(async { panic!("a made-up panic") })
    });
    assert_eq!(reason(&first, broken).await, "CommandOutcomeUnknown");
    let again = request("Publish", payload.clone(), never);
    assert_eq!(reason(&first, again).await, "CommandOutcomeUnknown");
    // One that panics before it has anything to wait for is no different.
    let sooner = request("Publish", json!({ "commandId": id(2) }), || {
        panic!("a made-up panic")
    });
    assert_eq!(reason(&first, sooner).await, "CommandOutcomeUnknown");
    // The next is taken as ever.
    let next = request(
        "Publish",
        json!({ "commandId": id(3) }),
        says(json!({ "id": "published" })),
    );
    let next = first.commands.execute(next).await;
    assert_eq!(next.ok(), Some(json!({ "id": "published" })));
    first.scope.close().await;
    drop(first);
    let second = home(&file, 2).await;
    let again = request("Publish", payload, never);
    assert_eq!(reason(&second, again).await, "CommandOutcomeUnknown");
}
