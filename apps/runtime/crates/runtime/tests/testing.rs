//! The runtime as the conformance harness holds it: on a clock that stands and ids by a seed, asked over the pipe
//! (packages/contracts/src/testing/control.ts).

#![cfg(all(unix, feature = "testing"))]

mod support;

use std::path::{Path, PathBuf};

use althar_wire::API_VERSION;
use serde_json::{Value, json};
use support::{App, profile, start, start_with, store};

const CONTROL: (&str, &str) = (
    "ALTHAR_TEST_CONTROL",
    r#"{"clock":"2026-12-01T09:00:00.000Z","ids":"a seed"}"#,
);

fn ask(app: &mut App, ask: Value) -> Value {
    let mut message = json!({ "type": "test", "requestId": "1" });
    for (name, value) in ask.as_object().unwrap() {
        message[name] = value.clone();
    }
    app.post(0, message);
    let mut said = app.said();
    let answered = said.as_object_mut().unwrap();
    assert_eq!(answered.remove("type"), Some("tested".into()));
    assert_eq!(answered.remove("requestId"), Some("1".into()));
    said
}

#[test]
fn stands_on_its_clock_and_seed_and_does_what_it_is_asked() {
    let profile = profile();
    let mut app = start_with(profile.path(), &[CONTROL]);
    // Asked before it is up, it is done once it is.
    app.post(
        0,
        json!({ "type": "test", "requestId": "0", "do": "settle" }),
    );
    app.ready();
    assert_eq!(
        app.said(),
        json!({ "type": "tested", "requestId": "0", "value": null })
    );
    let nothing = json!({ "value": null });
    assert_eq!(
        ask(&mut app, json!({ "do": "advance", "ms": 60_000 })),
        nothing
    );
    assert_eq!(ask(&mut app, json!({ "do": "settle" })), nothing);
    assert_eq!(
        ask(&mut app, json!({ "do": "ids", "seed": "a seed" })),
        nothing
    );
    assert_eq!(
        ask(&mut app, json!({ "do": "tick", "loop": "Nothing.here" })),
        json!({ "error": "No background work is named Nothing.here." })
    );
    app.post(0, json!({ "type": "shutdown" }));
    assert_eq!(app.ended().0, Some(0));
    let launch: (String, String, String) = store(profile.path())
        .query_row(
            "SELECT id, started_at, ended_at FROM runtime_instances",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (launch.1.as_str(), launch.2.as_str()),
        ("2026-12-01T09:00:00.000Z", "2026-12-01T09:01:00.000Z")
    );
    // Another started the same makes the same id.
    let again = support::profile();
    let mut app = start_with(again.path(), &[CONTROL]);
    app.ready();
    let id: String = store(again.path())
        .query_row("SELECT id FROM runtime_instances", [], |row| row.get(0))
        .unwrap();
    assert_eq!(id, launch.0);
}

#[test]
fn trims_and_jumps_a_log_and_serves_a_connection_as_someone_else() {
    let profile = profile();
    let mut app = start_with(profile.path(), &[CONTROL]);
    app.ready();
    for (c, opened) in [(1, "device"), (2, "actor")] {
        app.post(0, json!({ "type": "open-window", "c": c, "as": opened }));
    }
    // Each is told the server is ready once its device is registered.
    let mut ready: Vec<u32> = (0..2).map(|_| app.next().0).collect();
    ready.sort_unstable();
    assert_eq!(ready, [1, 2]);
    let home = "home_11111111111111111111111111111111";
    assert_eq!(
        ask(&mut app, json!({ "do": "trim", "log": home })),
        json!({ "value": null })
    );
    app.post(0, json!({ "type": "shutdown" }));
    assert_eq!(app.ended().0, Some(0));
    let store = store(profile.path());
    let devices: Vec<(String, String)> = store
        .prepare("SELECT c.role, a.display_name FROM client_devices c JOIN actors a ON a.id = c.actor_id ORDER BY role")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        devices,
        [
            ("paired_device".into(), "You".into()),
            ("socket".into(), "Another person".into())
        ]
    );
    let places: Vec<i64> = store
        .prepare("SELECT sequence FROM change_log_places WHERE log = ''")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(places, [2]);
}

/// Every file under a folder.
fn files(folder: &Path, all: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, all);
        } else if path.is_file() {
            all.push(path);
        }
    }
}

#[test]
fn keeps_a_pasted_token_out_of_the_profile_its_log_and_its_answers() {
    let token = "made-up-for-a-test-and-nowhere-else";
    let profile = profile();
    let fakes = [
        ("ALTHAR_FAKE_AGENTS", "1"),
        ("ALTHAR_FAKE_AGENT", "no-such"),
    ];
    let mut app = start_with(profile.path(), &[CONTROL, fakes[0], fakes[1]]);
    app.ready();
    app.post(0, json!({ "type": "open-window", "c": 1, "as": "device" }));
    assert_eq!(app.next(), (1, json!([0])));
    // Taken, sent again and refused: each keeps a receipt, or says no.
    let connect = |n: u32, product: &str| {
        let payload =
            json!({ "commandId": format!("cmd_{n:032}"), "product": product, "token": token });
        let headers = [["x-althar-api-version", &API_VERSION.to_string()]];
        json!([0, { "_tag": "Request", "id": n, "tag": "ConnectToken", "payload": payload, "headers": headers }])
    };
    for (call, taken) in [
        (connect(1, "github"), true),
        (connect(1, "github"), true),
        (connect(2, "linear"), false),
    ] {
        app.post(1, call);
        let (_, said) = app.next();
        let ended = if taken { "Success" } else { "Failure" };
        assert_eq!(said[1]["exit"]["_tag"], ended, "{said}");
        assert!(!said.to_string().contains(token), "{said}");
    }
    app.post(0, json!({ "type": "shutdown" }));
    let (code, out, err) = app.ended();
    assert_eq!(code, Some(0));
    assert!(!out.contains(token) && !err.contains(token), "{out}{err}");
    let made: i64 = store(profile.path())
        .query_row("SELECT count(*) FROM connections", [], |row| row.get(0))
        .unwrap();
    assert_eq!(made, 1);
    let mut kept = Vec::new();
    files(profile.path(), &mut kept);
    for file in kept {
        let holds = std::fs::read(&file).unwrap();
        let found = holds
            .windows(token.len())
            .any(|part| part == token.as_bytes());
        assert!(!found, "{}", file.display());
    }
}

#[test]
fn takes_the_computers_time_where_nothing_holds_it() {
    let profile = profile();
    let mut app = start(profile.path());
    app.ready();
    app.post(0, json!({ "type": "shutdown" }));
    assert_eq!(app.ended().0, Some(0));
    let at: String = store(profile.path())
        .query_row("SELECT started_at FROM runtime_instances", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_ne!(at, "2026-12-01T09:00:00.000Z");
}

/// What the app is told next of a crash, past anything else it is told.
fn crash(app: &mut App) -> Value {
    loop {
        let mut said = app.said();
        if said["type"] == "crash" {
            return said["crash"].take();
        }
    }
}

fn is_told(crash: &Value, how: &str) {
    assert_eq!(
        (&crash["how"], &crash["name"]),
        (&json!(how), &json!("Panic"))
    );
    let message = crash["message"].as_str().unwrap();
    assert!(
        message.starts_with("a made-up panic (") && message.contains("host.rs:"),
        "{message}"
    );
}

/// The app hears of each, which it reports. Background work that panics ends alone, and the runtime goes on.
#[test]
fn a_panic_in_background_work_is_told_and_the_runtime_goes_on() {
    let profile = profile();
    let mut app = start_with(profile.path(), &[CONTROL]);
    app.ready();
    app.post(0, json!({ "type": "test-panic", "in": "work" }));
    is_told(&crash(&mut app), "handled");
    assert_eq!(
        ask(&mut app, json!({ "do": "settle" })),
        json!({ "value": null })
    );
    app.post(0, json!({ "type": "shutdown" }));
    assert_eq!(app.ended().0, Some(0));
}

/// One in what hosts it ends the program, as a failure, which the app starts again: it has heard why by then, and the launch
/// isn't taken for one that closed.
#[test]
fn a_panic_in_what_hosts_it_is_told_before_the_program_ends() {
    let profile = profile();
    let mut app = start_with(profile.path(), &[CONTROL]);
    app.ready();
    app.post(0, json!({ "type": "test-panic", "in": "host" }));
    is_told(&crash(&mut app), "defect");
    let (code, log, errors) = app.ended();
    assert_eq!(code, Some(1));
    assert!(log.contains("message=Panicked"), "{log}");
    assert!(errors.contains("a made-up panic"), "{errors}");
    let ended = "SELECT count(*) FROM runtime_instances WHERE ended_at IS NULL";
    let ended: i64 = store(profile.path())
        .query_row(ended, [], |row| row.get(0))
        .unwrap();
    assert_eq!(ended, 1);
    // Started again on the same profile, it is there.
    let mut again = start(profile.path());
    again.ready();
    again.post(0, json!({ "type": "shutdown" }));
    assert_eq!(again.ended().0, Some(0));
}

/// What ran late is said in the log only where the app asks, as the desktop app does.
#[test]
fn watches_what_runs_late_where_it_is_asked_to() {
    let tick = json!({ "do": "tick", "loop": "Lag.watch" });
    for (asked, answer) in [
        (Some(("ALTHAR_LAG_LOG", "1")), json!({ "value": null })),
        (
            None,
            json!({ "error": "No background work is named Lag.watch." }),
        ),
    ] {
        let profile = profile();
        let environment: Vec<_> = asked.into_iter().collect();
        let mut app = start_with(profile.path(), &[&environment[..], &[CONTROL]].concat());
        app.ready();
        assert_eq!(ask(&mut app, tick.clone()), answer);
        app.post(0, json!({ "type": "shutdown" }));
        assert_eq!(app.ended().0, Some(0));
    }
}
