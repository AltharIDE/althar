//! What an automation is, held to the TypeScript's (packages/runtime/tests/workflow/tasks/automationVectors.test.ts); and what an
//! agent may do of one: nothing it makes, changes or asks for is on until the person turns it on, as they saw it. How each
//! call answers and what the store then holds is held by the harness (packages/runtime-conformance/scenarios/automations.ts).

#[path = "../../store/tests/support/mod.rs"]
mod support;

use std::time::Duration;

use althar_record::Writing;
use althar_record::json::Json;
use althar_rt_store::items::At;
use althar_rt_store::{ActError, ReadError};
use althar_rt_workflow::automations::{self, By, Definition, Seen};
use serde_json::{Value, json};

use support::home::{Home, PERSON, PROJECT, THREAD};
use support::{Vector, vectors};

const AT: &str = "2026-11-02T08:00:00.000Z";
const COORDINATOR: &str = "act_00000000000000000000000000000003";
const DEVICE: &str = "dev_00000000000000000000000000000001";

fn definition(value: &Json) -> Option<Definition> {
    Definition::of(&serde_json::from_str(&value.text()).unwrap())
}

#[test]
fn a_definition_is_read_kept_said_and_compared_as_the_typescript_does() {
    for Vector {
        name,
        input,
        output,
    } in vectors("automations.json")
    {
        let was = definition(input.get("was").unwrap()).unwrap();
        let read = definition(input.get("given").unwrap()).map(|read| {
            althar_record::fields! {
                "name" => read.name(),
                "parts" => read.parts(),
                "says" => read.schedule_in_line(),
                "waits" => read.widens(&was),
            }
        });
        assert_eq!(
            read.unwrap_or(Json::Null).pretty(),
            output.pretty(),
            "{name}"
        );
    }
}

/// A home with one project, whose coordinator has a thread.
fn home() -> Home {
    let home = Home::of(&Json::Null);
    let sql = format!(
        "PRAGMA foreign_keys = OFF;
         INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{PERSON}', 'person', 'You', '{AT}'),
           ('{COORDINATOR}', 'coordinator', 'Coordinator', '{AT}');
         INSERT INTO devices (id, name, created_at) VALUES ('{DEVICE}', 'Mac', '{AT}');
         INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES ('{PROJECT}', 'meridian', 'Meridian', '{PERSON}', '{AT}');
         INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at) VALUES ('{THREAD}', '{PROJECT}', 'coordinator', '{COORDINATOR}', '{AT}');"
    );
    home.beside.execute_batch(&sql).unwrap();
    home
}

fn notes(more: &Value) -> Definition {
    let mut whole = json!({
        "name": "Release notes",
        "prompt": "Write them.",
        "schedule": { "every": "week", "days": [5], "at": "17:00" },
        "zone": "UTC",
        "lead": { "agentId": "codex", "model": null },
        "work": { "kind": "task", "review": null, "end": null },
        "allowEverything": true,
        "minutes": 45,
        "late": "once",
    });
    for (name, value) in more.as_object().unwrap() {
        whole[name] = value.clone();
    }
    Definition::of(&whole).unwrap()
}

async fn writes<T: Send + 'static>(
    home: &Home,
    write: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
) -> Result<T, ActError> {
    home.ledger.write(None, write).await
}

const COORDINATORS: By<'_> = By {
    actor_id: COORDINATOR,
    device_id: DEVICE,
};

async fn proposed(home: &Home, more: Value) -> String {
    let proposed = writes(home, move |writing| {
        let at = At::of(PROJECT, THREAD);
        automations::propose(writing, COORDINATORS, &at, &notes(&more))
    });
    proposed.await.unwrap()
}

/// An agent's change of one it read at `revision`; whether it waits for the person.
async fn changed(home: &Home, id: &str, revision: i64, more: Value) -> Result<bool, ActError> {
    let id = id.to_owned();
    let changed = writes(home, move |writing| {
        let at = At::of(PROJECT, THREAD);
        let seen = Seen {
            automation_id: &id,
            revision,
        };
        automations::change_for(writing, COORDINATOR, &at, seen, &notes(&more))
    });
    changed.await.map(|changed| changed.waits)
}

async fn turned_on(home: &Home, id: &str, seen: i64) -> Result<(), ActError> {
    let id = id.to_owned();
    writes(home, move |writing| {
        automations::turn_on(writing, PERSON, &id, None, Some(seen))
    })
    .await
}

/// How each stands, with its definition's number.
fn stands(home: &Home) -> String {
    let sql = "SELECT state, definition, paused_by FROM automations ORDER BY created_at, rowid";
    home.read(sql).text()
}

#[tokio::test]
async fn what_an_agent_makes_or_changes_or_asks_for_is_on_only_once_the_person_turns_it_on() {
    let home = home();
    let id = proposed(&home, json!({})).await;
    assert_eq!(stands(&home), r#"[["proposed",1,null]]"#);
    // Shorter or not, one never turned on stays so.
    assert!(
        !changed(&home, &id, 1, json!({ "minutes": 240 }))
            .await
            .unwrap()
    );
    let asked = id.clone();
    writes(&home, move |writing| {
        automations::ask_to_resume(writing, &At::of(PROJECT, THREAD), &asked)
    })
    .await
    .unwrap();
    assert_eq!(stands(&home), r#"[["proposed",2,null]]"#);
    // The person's press is on what they saw.
    assert!(matches!(
        turned_on(&home, &id, 1).await,
        Err(ActError::Refused(_))
    ));
    assert_eq!(stands(&home), r#"[["proposed",2,null]]"#);
    turned_on(&home, &id, 2).await.unwrap();
    assert_eq!(stands(&home), r#"[["on",2,null]]"#);
    assert!(
        !changed(&home, &id, 2, json!({ "minutes": 30 }))
            .await
            .unwrap()
    );
    assert_eq!(stands(&home), r#"[["on",3,null]]"#);
    assert!(
        changed(&home, &id, 3, json!({ "minutes": 31 }))
            .await
            .unwrap()
    );
    assert_eq!(stands(&home), r#"[["proposed",4,null]]"#);
}

/// The TypeScript writes what the agent made of what it read, over whatever the person changed as it did.
#[tokio::test]
async fn an_agents_change_never_overwrites_one_made_since_it_read() {
    let home = home();
    let id = proposed(&home, json!({})).await;
    let theirs = id.clone();
    writes(&home, move |writing| {
        automations::change(
            writing,
            PERSON,
            &theirs,
            &notes(&json!({ "prompt": "Mine." })),
        )
    })
    .await
    .unwrap();
    let refused = changed(&home, &id, 1, json!({ "minutes": 30 })).await;
    let Err(ActError::Read(ReadError::Refused { words, .. })) = refused else {
        panic!("made: {refused:?}");
    };
    assert_eq!(
        words,
        "“Release notes” changed as you asked, so nothing of it was changed. Call it again."
    );
    let prompts = "SELECT prompt FROM automation_definitions ORDER BY number";
    assert_eq!(home.read(prompts).text(), r#"[["Write them."],["Mine."]]"#);
}

/// What was so before it listened for something else doesn't run it.
#[tokio::test]
async fn one_that_is_on_starts_over_where_it_comes_to_listen_for_something_else() {
    let home = home();
    let id = proposed(&home, json!({ "schedule": { "every": "issueOpened" } })).await;
    turned_on(&home, &id, 1).await.unwrap();
    let since = |home: &Home| home.read("SELECT since FROM automations").text();
    let first = since(&home);
    let to = |more: Value| {
        let (home, id) = (&home, id.clone());
        async move {
            home.clock.advance(Duration::from_secs(60)).await;
            let write = move |writing: &Writing<'_>| {
                automations::change(writing, PERSON, &id, &notes(&more))
            };
            writes(home, write).await.unwrap();
        }
    };
    to(json!({ "schedule": { "every": "issueOpened" }, "minutes": 60 })).await;
    assert_eq!(since(&home), first);
    let narrowed = json!({ "every": "issueOpened", "only": [{ "field": "title", "match": "is", "value": "x" }] });
    to(json!({ "schedule": narrowed })).await;
    let second = since(&home);
    assert_ne!(second, first);
    to(json!({ "schedule": { "every": "hour", "minute": 5 } })).await;
    assert_eq!(since(&home), second);
}
