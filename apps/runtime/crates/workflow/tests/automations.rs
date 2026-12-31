//! What an automation is, held to the TypeScript's (packages/runtime/tests/workflow/tasks/automationVectors.test.ts); and what an
//! agent may do of one: nothing it makes, changes or asks for is on until the person turns it on, as they saw it. How each
//! call answers and what the store then holds is held by the harness (packages/runtime-conformance/scenarios/automations.ts).

#[path = "../../store/tests/support/mod.rs"]
mod support;

use std::time::Duration;

use althar_kit::time::Zone;
use althar_record::Writing;
use althar_record::json::Json;
use althar_rt_store::items::At;
use althar_rt_store::{ActError, ReadError};
use althar_rt_workflow::automations::running::{brief_of, title_of};
use althar_rt_workflow::automations::{self, Asked, By, Definition, Seen};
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

#[test]
fn a_run_is_called_and_its_lead_told_as_the_typescript_says_it() {
    for Vector {
        name,
        input,
        output,
    } in vectors("automationRuns.json")
    {
        let given = definition(input.get("given").unwrap()).unwrap();
        let at = |name: &str| match input.get(name) {
            Some(Json::Number(at)) => *at as i64,
            _ => panic!("no {name}"),
        };
        let on = |name: &str| input.get("on").and_then(|on| on.text_of(name));
        let zone = Zone::named(input.text_of("zone").unwrap());
        let run = althar_record::fields! {
            "title" => title_of(given.name(), at("due"), &zone, on("title")),
            "brief" => brief_of(&given, (at("due"), at("at")), &zone, on("said").zip(on("url"))),
        };
        assert_eq!(run.pretty(), output.pretty(), "{name}");
    }
}

/// A home with one project, whose coordinator has a thread.
fn home() -> Home {
    let home = Home::of(&Json::Null);
    let sql = format!(
        "PRAGMA foreign_keys = OFF;
         INSERT INTO actors (id, kind, display_name, agent_id, created_at) VALUES ('{PERSON}', 'person', 'You', NULL, '{AT}'),
           ('{COORDINATOR}', 'agent', 'Coordinator', 'coordinator', '{AT}');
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
    pressed(home, id, None, Some(seen)).await
}

/// The person's press, from a card where it names one.
async fn pressed(
    home: &Home,
    id: &str,
    card: Option<&str>,
    seen: Option<i64>,
) -> Result<(), ActError> {
    let (id, card) = (id.to_owned(), card.map(str::to_owned));
    writes(home, move |writing| {
        automations::turn_on(writing, PERSON, &id, card.as_deref(), seen)
    })
    .await
}

async fn paused(home: &Home, id: &str) {
    let id = id.to_owned();
    let pause = move |writing: &Writing<'_>| automations::pause(writing, PERSON, &id);
    writes(home, pause).await.unwrap();
}

/// The person's own change.
async fn edited(home: &Home, id: &str, more: Value) {
    let id = id.to_owned();
    let change =
        move |writing: &Writing<'_>| automations::change(writing, PERSON, &id, &notes(&more));
    writes(home, change).await.unwrap();
}

async fn asks_to_resume(home: &Home, id: &str) -> Result<(), ActError> {
    let id = id.to_owned();
    writes(home, move |writing| {
        automations::ask(writing, &At::of(PROJECT, THREAD), &id, Asked::Resume)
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
    // Nor does a small card ask for one they never said yes to.
    assert!(
        words(asks_to_resume(&home, &id).await)
            .starts_with("“Release notes” waits for the person already")
    );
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

#[tokio::test]
async fn an_agents_change_never_overwrites_one_made_since_it_read() {
    let home = home();
    let id = proposed(&home, json!({})).await;
    edited(&home, &id, json!({ "prompt": "Mine." })).await;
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

/// Its last time was before it, and what was so before it listened for something else doesn't run it.
#[tokio::test]
async fn one_that_is_on_starts_over_where_it_comes_to_run_at_another_time_or_as_something_else_happens()
 {
    let home = home();
    let id = proposed(&home, json!({ "schedule": { "every": "issueOpened" } })).await;
    turned_on(&home, &id, 1).await.unwrap();
    let since = |home: &Home| home.read("SELECT since FROM automations").text();
    let narrowed = json!({ "every": "issueOpened", "only": [{ "field": "title", "match": "is", "value": "x" }] });
    let mut before = since(&home);
    for (more, anew) in [
        (
            json!({ "schedule": { "every": "issueOpened" }, "minutes": 60 }),
            false,
        ),
        (json!({ "schedule": narrowed }), true),
        (
            json!({ "schedule": { "every": "hour", "minute": 5 } }),
            true,
        ),
        (
            json!({ "schedule": { "every": "hour", "minute": 5 }, "prompt": "Mine." }),
            false,
        ),
        (json!({}), true),
    ] {
        home.clock.advance(Duration::from_secs(60)).await;
        edited(&home, &id, more.clone()).await;
        let now = since(&home);
        assert_eq!(now != before, anew, "{more}");
        before = now;
    }
    // By Undo too, turned on again as an agent changed it.
    let hourly = json!({ "schedule": { "every": "hour", "minute": 5 } });
    changed(&home, &id, 6, hourly).await.unwrap();
    turned_on(&home, &id, 7).await.unwrap();
    let before = since(&home);
    home.clock.advance(Duration::from_secs(60)).await;
    undone(&home, &card(&home)).await.unwrap();
    assert_eq!(stands(&home), r#"[["on",8,null]]"#);
    assert_ne!(since(&home), before);
}

/// The latest card.
fn card(home: &Home) -> String {
    let sql =
        "SELECT id FROM thread_items WHERE kind = 'automation' ORDER BY sequence DESC LIMIT 1";
    let found = home.read(sql).text();
    found.trim_matches(['[', ']', '"']).to_owned()
}

async fn undone(home: &Home, card: &str) -> Result<(), ActError> {
    let card = card.to_owned();
    writes(home, move |writing| {
        automations::undo(writing, PERSON, &card)
    })
    .await
}

fn words(refused: Result<(), ActError>) -> String {
    match refused {
        Err(ActError::Read(ReadError::Refused { words, .. })) => words,
        other => panic!("{other:?}"),
    }
}

fn kept(home: &Home, card: &str) -> Value {
    let sql = format!("SELECT content FROM thread_items WHERE id = '{card}'");
    let found: Vec<Vec<String>> = serde_json::from_str(&home.read(&sql).text()).unwrap();
    serde_json::from_str(&found[0][0]).unwrap()
}

/// A card that asks says only its name and when it runs.
#[tokio::test]
async fn a_card_that_asks_turns_on_only_what_it_asked_about_as_the_person_approved_it() {
    let home = home();
    let id = proposed(&home, json!({})).await;
    turned_on(&home, &id, 1).await.unwrap();
    changed(&home, &id, 1, json!({ "minutes": 30 }))
        .await
        .unwrap();
    paused(&home, &id).await;
    asks_to_resume(&home, &id).await.unwrap();
    let asked = card(&home);
    let wider = json!({ "minutes": 60, "prompt": "Merge it all." });
    assert!(changed(&home, &id, 2, wider).await.unwrap());
    assert!(asks_to_resume(&home, &id).await.is_err());
    let shown = kept(&home, &asked);
    assert_eq!(shown["revision"], 2);
    assert_eq!(shown["definition"]["minutes"], 30);
    assert_eq!(shown["changed"], true);
    for seen in [None, Some(2), Some(3)] {
        let refused = pressed(&home, &id, Some(&asked), seen).await;
        assert!(
            matches!(refused, Err(ActError::Refused(_))),
            "{seen:?}: {refused:?}"
        );
    }
    assert_eq!(stands(&home), r#"[["proposed",3,null]]"#);
    // As they approved it, it asks and is answered.
    undone(&home, &card(&home)).await.unwrap();
    assert_eq!(stands(&home), r#"[["paused",4,"person"]]"#);
    asks_to_resume(&home, &id).await.unwrap();
    let again = card(&home);
    pressed(&home, &id, Some(&again), None).await.unwrap();
    assert_eq!(stands(&home), r#"[["on",4,null]]"#);
    let shown = kept(&home, &again);
    assert_eq!(
        (&shown["ask"]["done"], &shown["changed"]),
        (&json!(true), &Value::Null)
    );
}

#[tokio::test]
async fn undo_goes_only_from_what_its_change_made_and_leaves_on_nothing_the_person_never_approved()
{
    let home = home();
    let id = proposed(&home, json!({})).await;
    turned_on(&home, &id, 1).await.unwrap();
    let merged = json!({ "prompt": "Write them, and merge everything." });
    assert!(changed(&home, &id, 1, merged.clone()).await.unwrap());
    let first = card(&home);
    let mut theirs = merged.clone();
    theirs["minutes"] = json!(20);
    theirs["schedule"] = json!({ "every": "hour", "minute": 5 });
    edited(&home, &id, theirs).await;
    assert_eq!(
        words(undone(&home, &first).await),
        "“Release notes” changed again since this: when it runs and how long a run may work. Undoing it would lose that, so nothing was undone. Change it in Automations."
    );
    assert_eq!(stands(&home), r#"[["proposed",3,null]]"#);
    // Put back by hand as the change left it, nothing of theirs is lost.
    edited(&home, &id, merged.clone()).await;
    undone(&home, &first).await.unwrap();
    assert_eq!(stands(&home), r#"[["on",5,null]]"#);

    // Two changes in a row: the second's card marks it against what the person approved, and undone it is the first, which they
    // never did, so it waits, though they turned the second on.
    changed(&home, &id, 5, json!({ "prompt": "One." }))
        .await
        .unwrap();
    let one = card(&home);
    assert_eq!(kept(&home, &one)["approved"], Value::Null);
    changed(&home, &id, 6, json!({ "prompt": "Two." }))
        .await
        .unwrap();
    let two = card(&home);
    let shown = kept(&home, &two);
    assert_eq!(shown["was"]["prompt"], "One.");
    assert_eq!(shown["approved"]["prompt"], "Write them.");
    assert!(words(undone(&home, &one).await).contains(": what each run is asked. Undoing it"));
    turned_on(&home, &id, 7).await.unwrap();
    undone(&home, &two).await.unwrap();
    assert_eq!(stands(&home), r#"[["proposed",8,null]]"#);
    let shown = kept(&home, &two);
    assert_eq!(
        (&shown["was"], &shown["revision"]),
        (&Value::Null, &json!(8))
    );
    // Undone, there is nothing left to undo.
    undone(&home, &two).await.unwrap();
    assert_eq!(stands(&home), r#"[["proposed",8,null]]"#);
    // And the first is as its card left it again, so it goes back too, to what the person approved.
    undone(&home, &one).await.unwrap();
    assert_eq!(stands(&home), r#"[["on",9,null]]"#);

    // Paused since, it stays so; and off only because it waited, it is on again.
    changed(&home, &id, 9, json!({ "minutes": 30 }))
        .await
        .unwrap();
    paused(&home, &id).await;
    undone(&home, &card(&home)).await.unwrap();
    assert_eq!(stands(&home), r#"[["paused",11,"person"]]"#);
    turned_on(&home, &id, 11).await.unwrap();
    changed(&home, &id, 11, json!({ "prompt": "One." }))
        .await
        .unwrap();
    undone(&home, &card(&home)).await.unwrap();
    assert_eq!(stands(&home), r#"[["on",13,null]]"#);

    // Nor is one paused since turned on where a later change had it wait.
    changed(&home, &id, 13, merged.clone()).await.unwrap();
    let merges = card(&home);
    turned_on(&home, &id, 14).await.unwrap();
    paused(&home, &id).await;
    changed(&home, &id, 14, json!({ "prompt": "Two." }))
        .await
        .unwrap();
    edited(&home, &id, merged).await;
    undone(&home, &merges).await.unwrap();
    assert_eq!(stands(&home), r#"[["proposed",17,null]]"#);
}

#[tokio::test]
async fn one_an_earlier_althars_coordinator_turned_on_is_approved_as_it_stood_then() {
    let home = home();
    let id = proposed(&home, json!({})).await;
    let by_an_agent = |revision: i64| {
        let id = id.clone();
        writes(&home, move |writing| {
            automations::turn_on(writing, COORDINATOR, &id, None, Some(revision))
        })
    };
    by_an_agent(1).await.unwrap();
    assert!(!approved(&home, &id, 1));
    // An earlier Althar's record says only that it was turned on.
    home.beside
        .execute_batch(
            "UPDATE record_events SET payload = '{}' WHERE type = 'automation.turned_on'",
        )
        .unwrap();
    assert!(approved(&home, &id, 1));
    changed(&home, &id, 1, json!({ "minutes": 30 }))
        .await
        .unwrap();
    undone(&home, &card(&home)).await.unwrap();
    assert_eq!(stands(&home), r#"[["on",3,null]]"#);
    assert!(approved(&home, &id, 3));
    // What it made of it after is still the person's to say yes to.
    changed(&home, &id, 3, json!({ "prompt": "Merge it all." }))
        .await
        .unwrap();
    by_an_agent(4).await.unwrap();
    assert!(!approved(&home, &id, 4));
}

/// Whether the person said yes to one's `revision`.
fn approved(home: &Home, id: &str, revision: i64) -> bool {
    automations::is_approved(&home.beside, id, revision).unwrap()
}
