//! The runtime as the conformance harness holds it: on a clock that stands and ids by a seed, asked over the pipe
//! (packages/contracts/src/testing/control.ts).

#![cfg(all(unix, feature = "testing"))]

mod support;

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
