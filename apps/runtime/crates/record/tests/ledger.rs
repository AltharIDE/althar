//! The ledger: digests held to the TypeScript's, and what a write leaves on the record, the feed and the receipts.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

use althar_domain::{AggregateType, Heard, MovePolicy, SeededRandom, TaskState, kinds};
use althar_record::json::{Json, environment_digest, sha256_hex};
use althar_record::ledger::Table;
use althar_record::states::tasks::{move_task, move_task_from, new_task};
use althar_record::states::{Move, MoveFrom};
use althar_record::{
    Cause, Change, Envelope, Fact, Lane, Ledger, Making, Options, Store, WriteError, Writing,
    fields, set, sql,
};
use serde_json::Value;

const NOON: i64 = 1_796_126_400_000;

struct Vector {
    name: String,
    input: Value,
    output: Value,
}

fn vectors(kept: &str) -> Vec<Vector> {
    let cases: Vec<Value> = serde_json::from_str(kept).unwrap();
    cases
        .into_iter()
        .map(|mut case| Vector {
            name: case["name"].as_str().unwrap().to_owned(),
            input: case["input"].take(),
            output: case["output"].take(),
        })
        .collect()
}

#[test]
fn digests_what_the_typescript_does() {
    let cases = vectors(include_str!("vectors/json.json"));
    assert!(cases.len() > 15);
    for Vector {
        name,
        input,
        output,
    } in cases
    {
        let canonical = Json::from(input).canonical();
        assert_eq!(canonical, output["canonical"].as_str().unwrap(), "{name}");
        assert_eq!(
            sha256_hex(&canonical),
            output["digest"].as_str().unwrap(),
            "{name}"
        );
        assert_eq!(Json::parse(&canonical).unwrap().text(), canonical, "{name}");
    }
}

#[test]
fn json_read_and_written_again_keeps_the_order_it_came_in() {
    let card =
        r#"{"title":"“so” \n🙂","phase":"ready","n":[1,-0.5,null,true,{}],"plan":{"b":1,"a":[]}}"#;
    let mut read = Json::parse(card).unwrap();
    assert_eq!(read.text(), card);
    read.set_before("title", "Now", &[]);
    read.set_before("keptAt", "then", &["none", "plan"]);
    read.set_before("last", Json::Null, &["none"]);
    read.remove("n");
    assert_eq!(
        read.text(),
        r#"{"title":"Now","phase":"ready","keptAt":"then","plan":{"b":1,"a":[]},"last":null}"#
    );
    assert_eq!(
        Json::parse(r#"{"a":1,"b":2,"a":3}"#).unwrap().text(),
        r#"{"a":3,"b":2}"#
    );
}

#[test]
fn digests_a_command_as_its_receipt_does() {
    for Vector {
        name,
        mut input,
        output,
    } in vectors(include_str!("vectors/payloadDigests.json"))
    {
        let command_type = match input["commandType"].as_str() {
            Some("task.create") => "task.create",
            _ => "task.rename",
        };
        let envelope = Envelope {
            on_behalf_of: input["onBehalfOf"].as_str().map(str::to_owned),
            payload: input["payload"].take().into(),
            ..envelope(command_type, "1")
        };
        assert_eq!(envelope.digest(), output.as_str().unwrap(), "{name}");
    }
}

#[test]
fn digests_an_environment_as_a_process_record_does() {
    for case in vectors(include_str!("vectors/environmentDigests.json")) {
        let variables = case.input.as_object().unwrap();
        let digest = environment_digest(
            variables
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str().unwrap())),
        );
        assert_eq!(digest, case.output.as_str().unwrap(), "{}", case.name);
    }
}

#[test]
fn keeps_the_order_fields_are_given_in() {
    let absent: Option<&str> = None;
    let said = fields! {
        "title" => "a",
        "gone" if absent,
        "by" if Some("b"),
        "at" => None::<String>,
        "n" => vec![1_i64, 2],
        "2" => 1.5,
        "1" => true,
    };
    assert_eq!(
        said.text(),
        r#"{"1":true,"2":1.5,"title":"a","by":"b","at":null,"n":[1,2]}"#
    );
}

/// A store in memory with who acts in it, a project and a clock that stands still.
struct Home {
    ledger: Ledger,
    grown: Arc<AtomicUsize>,
    clock: Arc<AtomicI64>,
}

const ACTOR: &str = "act_11111111111111111111111111111111";
const DEVICE: &str = "dev_11111111111111111111111111111111";
const PROJECT: &str = "proj_11111111111111111111111111111111";

/// An id as the store takes it, of one said short: `task_1`.
fn whole(short: &str) -> String {
    let (kind, digit) = short.rsplit_once('_').unwrap();
    format!("{kind}_{}", digit.repeat(32))
}

fn envelope(command_type: &'static str, id: &str) -> Envelope {
    Envelope {
        command_id: format!("cmd_{}", id.repeat(32)),
        command_type,
        actor_id: ACTOR.into(),
        on_behalf_of: None,
        device_id: DEVICE.into(),
        aggregate_id: None,
        payload: fields! { "title" => "a" },
    }
}

async fn home(moves: MovePolicy) -> Home {
    let store = Store::open(Options::memory()).unwrap();
    let clock = Arc::new(AtomicI64::new(NOON));
    let now = clock.clone();
    let making = Making::random_by(
        Arc::new(move || now.load(Ordering::SeqCst)),
        moves,
        SeededRandom::new(1),
    );
    let grown = Arc::new(AtomicUsize::new(0));
    let told = grown.clone();
    let ledger = Ledger::new(store, making, move || {
        told.fetch_add(1, Ordering::SeqCst);
    });
    ledger
        .write(None, |writing| {
            let at = writing.timestamp()?;
            writing.insert(&set!("devices"; "id" => DEVICE.to_owned(), "name" => "Mac".to_owned(), "created_at" => at.clone()))?;
            writing.insert(&set!("actors"; "id" => ACTOR.to_owned(), "kind" => "person".to_owned(), "display_name" => "You".to_owned(), "created_at" => at.clone()))?;
            writing.insert(&set!("projects"; "id" => PROJECT.to_owned(), "name" => "Ledger".to_owned(), "slug" => "ledger".to_owned(), "ink" => "rose".to_owned(), "created_by_actor_id" => ACTOR.to_owned(), "created_at" => at))
        })
        .await
        .unwrap();
    Home {
        ledger,
        grown,
        clock,
    }
}

fn task(writing: &Writing<'_>, id: &str, state: TaskState) -> Result<(), WriteError> {
    let columns = set!("tasks";
        "id" => whole(id),
        "project_id" => PROJECT.to_owned(),
        "slug" => id.replace('_', "-"),
        "title" => "A task".to_owned(),
        "created_by_actor_id" => ACTOR.to_owned(),
        "created_at" => writing.timestamp()?,
    );
    new_task(writing, state, columns, "tests")
}

fn renamed(writing: &Writing<'_>, id: &str, title: &str) -> Result<i64, WriteError> {
    let id = &whole(id);
    let revision = writing.change(id, &set!("tasks"; "title" => title.to_owned()))?;
    writing.record(&Fact {
        project_id: Some(PROJECT),
        aggregate_type: AggregateType::Task,
        aggregate_id: id,
        revision,
        kind: "task.renamed",
        payload: fields! { "title" => title },
        actor_id: ACTOR,
        command_id: None,
    })?;
    Ok(revision)
}

/// Text with its ids said short.
fn short(said: &str) -> String {
    ('0'..='9').fold(said.to_owned(), |said, digit| {
        said.replace(&digit.to_string().repeat(32), &digit.to_string())
    })
}

/// Rows as text, by a statement.
async fn asked(home: &Home, sql: &'static str) -> Vec<String> {
    let read = home
        .ledger
        .store()
        .read(Lane::Interactive, move |connection| {
            let mut statement = connection.prepare(sql)?;
            let columns = statement.column_count();
            let rows = statement.query_map([], |row| {
                let mut said = Vec::new();
                for at in 0..columns {
                    said.push(match row.get_ref(at)? {
                        rusqlite::types::ValueRef::Null => "-".to_owned(),
                        rusqlite::types::ValueRef::Integer(number) => number.to_string(),
                        other => other.as_str().unwrap_or("?").to_owned(),
                    });
                }
                Ok(short(&said.join(" ")))
            })?;
            rows.collect()
        });
    read.await.unwrap()
}

#[tokio::test]
async fn puts_a_fact_on_the_record_and_its_change_on_the_feed_with_its_cause() {
    let home = home(MovePolicy::refusing()).await;
    assert_eq!(
        home.grown.load(Ordering::SeqCst),
        0,
        "rows alone tell nobody"
    );
    let cause = Cause {
        actor_id: ACTOR.into(),
        command_id: Some(whole("cmd_9")),
    };
    home.ledger
        .write(Some(cause), |writing| {
            task(writing, "task_1", TaskState::Open)?;
            renamed(writing, "task_1", "Round")?;
            writing.notify(&Change {
                project_id: None,
                aggregate_type: AggregateType::Setting,
                aggregate_id: "settings:coAuthor",
                revision: 1,
            })
        })
        .await
        .unwrap();
    assert_eq!(home.grown.load(Ordering::SeqCst), 1, "once a transaction");
    assert_eq!(
        asked(&home, "SELECT aggregate_id, aggregate_revision, type, schema_version, payload, actor_id, command_id, occurred_at FROM record_events").await,
        [r#"task_1 2 task.renamed 1 {"title":"Round"} act_1 - 2026-12-01T12:00:00.000Z"#]
    );
    assert_eq!(
        asked(&home, "SELECT p.log, p.sequence, c.aggregate_type, o.task_id, o.thread_id, k.actor_id, k.command_id, length(c.checkpoint) FROM change_log c
            JOIN change_log_places p USING (cursor) JOIN change_log_of o USING (cursor) LEFT JOIN change_log_causes k USING (cursor) ORDER BY cursor").await,
        ["proj_1 1 task task_1 - act_1 cmd_9 32", " 1 setting - - act_1 cmd_9 32"]
    );
}

#[tokio::test]
async fn names_nobody_for_what_no_command_causes() {
    let home = home(MovePolicy::refusing()).await;
    home.ledger
        .write(None, |writing| {
            task(writing, "task_1", TaskState::Open)?;
            writing.notify(&Change {
                project_id: Some(PROJECT),
                aggregate_type: AggregateType::Task,
                aggregate_id: &whole("task_1"),
                revision: 1,
            })?;
            renamed(writing, "task_1", "Round")
        })
        .await
        .unwrap();
    assert_eq!(
        asked(
            &home,
            "SELECT cursor, actor_id, command_id FROM change_log_causes"
        )
        .await,
        ["2 act_1 -"]
    );
}

#[tokio::test]
async fn rolls_back_what_failed_and_tells_nobody() {
    let home = home(MovePolicy::refusing()).await;
    let failed = home
        .ledger
        .write(None, |writing| {
            task(writing, "task_1", TaskState::Open)?;
            renamed(writing, "task_1", "Round")?;
            renamed(writing, "task_2", "Nowhere")
        })
        .await;
    assert!(matches!(
        failed,
        Err(WriteError::RowNotFound { table: "tasks", .. })
    ));
    assert_eq!(home.grown.load(Ordering::SeqCst), 0);
    assert_eq!(asked(&home, "SELECT count(*) FROM change_log").await, ["0"]);
    assert_eq!(asked(&home, "SELECT count(*) FROM tasks").await, ["0"]);
}

#[tokio::test]
async fn does_what_waits_for_a_write_once_it_is_kept_and_never_where_it_isnt() {
    let home = home(MovePolicy::refusing()).await;
    let told = Arc::new(AtomicUsize::new(0));
    for (id, kept) in [("task_1", 1), ("task_1", 1), ("task_2", 2)] {
        let (tells, seen) = (told.clone(), told.clone());
        let before = told.load(Ordering::SeqCst);
        let wrote = home.ledger.write(None, move |writing| {
            writing.once_kept(move || {
                tells.fetch_add(1, Ordering::SeqCst);
            });
            // The same id twice is refused, after it was asked for.
            task(writing, id, TaskState::Open)?;
            assert_eq!(seen.load(Ordering::SeqCst), before);
            Ok::<_, WriteError>(())
        });
        let _ = wrote.await;
        assert_eq!(told.load(Ordering::SeqCst), kept);
    }
}

#[tokio::test]
async fn answers_a_retry_from_its_receipt_and_refuses_its_id_with_another_command() {
    let home = home(MovePolicy::refusing()).await;
    let once = |envelope: Envelope, title: &'static str| {
        home.ledger.write(None, move |writing| {
            writing.once(&envelope, Some(PROJECT), || {
                writing.insert(&set!("project_folders"; "id" => whole(&format!("pfo_{title}")), "project_id" => PROJECT.to_owned(), "device_id" => DEVICE.to_owned(), "path" => title.to_owned(), "created_at" => writing.timestamp()?))?;
                Ok::<_, WriteError>(title.to_owned())
            })
        })
    };
    assert_eq!(once(envelope("task.create", "1"), "a").await.unwrap(), "a");
    home.clock.fetch_add(60_000, Ordering::SeqCst);
    assert_eq!(once(envelope("task.create", "1"), "b").await.unwrap(), "a");
    let mut other = envelope("task.create", "1");
    other.payload = fields! { "title" => "b" };
    for reused in [other, envelope("task.rename", "1")] {
        assert!(matches!(
            once(reused, "c").await,
            Err(WriteError::CommandIdReused { .. })
        ));
    }
    let mut another = envelope("task.create", "1");
    another.actor_id = whole("act_2");
    assert!(
        once(another, "d").await.is_err(),
        "no such actor, so no receipt of theirs"
    );
    assert_eq!(
        asked(&home, "SELECT path FROM project_folders").await,
        ["a"]
    );
    assert_eq!(
        asked(&home, "SELECT command_type, schema_version, project_id, aggregate_id, result, received_at FROM command_receipts").await,
        [r#"task.create 1 proj_1 - "a" 2026-12-01T12:00:00.000Z"#]
    );
}

/// One actor's id says nothing of another's, and a command that answers nothing is done once like any other.
#[tokio::test]
async fn keeps_a_receipt_for_each_actor_and_of_a_command_that_answers_nothing() {
    let home = home(MovePolicy::refusing()).await;
    let theirs = whole("act_2");
    let other = theirs.clone();
    let made = home.ledger.write(None, move |writing| {
        writing.insert(&set!("actors"; "id" => other, "kind" => "person".to_owned(), "display_name" => "Lin".to_owned(), "created_at" => writing.timestamp()?))
    });
    made.await.unwrap();
    let says = |envelope: Envelope, answer: &'static str| {
        home.ledger.write(None, move |writing| {
            writing.once(&envelope, Some(PROJECT), || {
                Ok::<_, WriteError>(answer.to_owned())
            })
        })
    };
    let mine = says(envelope("task.create", "1"), "mine").await;
    assert_eq!(mine.unwrap(), "mine");
    let of_theirs = Envelope {
        actor_id: theirs,
        ..envelope("task.create", "1")
    };
    assert_eq!(says(of_theirs, "theirs").await.unwrap(), "theirs");

    let done = Arc::new(AtomicUsize::new(0));
    for _ in 0..2 {
        let done = done.clone();
        let quiet = home.ledger.write(None, move |writing| {
            writing.once(&envelope("task.touch", "2"), Some(PROJECT), || {
                done.fetch_add(1, Ordering::SeqCst);
                Ok::<_, WriteError>(())
            })
        });
        quiet.await.unwrap();
    }
    assert_eq!(done.load(Ordering::SeqCst), 1);
    assert_eq!(
        asked(
            &home,
            "SELECT actor_id, result FROM command_receipts ORDER BY command_id, actor_id"
        )
        .await,
        [r#"act_1 "mine""#, r#"act_2 "theirs""#, "act_1 null"]
    );
}

#[tokio::test]
async fn moves_along_the_lifecycle_and_refuses_an_edge_it_does_not_draw() {
    let heard = Heard::new();
    let home = home(MovePolicy::refusing().heard_by(heard.clone())).await;
    let edge = |to| Move {
        to,
        set: set!("tasks";),
        by: "Tests.move",
    };
    let moved = home
        .ledger
        .write(None, move |writing| {
            task(writing, "task_1", TaskState::Draft)?;
            let elsewhere = MoveFrom {
                from: &[TaskState::Done],
                edge: edge(TaskState::Open),
            };
            assert_eq!(move_task_from(writing, &whole("task_1"), elsewhere)?, None);
            move_task(writing, &whole("task_1"), edge(TaskState::Open))
        })
        .await
        .unwrap();
    assert_eq!(moved, 2);
    let refused = home
        .ledger
        .write(None, move |writing| {
            move_task(writing, &whole("task_1"), edge(TaskState::Draft))
        })
        .await
        .unwrap_err();
    let said = "A task may not move from open to draft, which its lifecycle doesn't draw: by Tests.move (task_1)";
    assert_eq!(short(&refused.to_string()), said);
    assert_eq!(
        heard
            .take()
            .iter()
            .map(|said| short(said))
            .collect::<Vec<_>>(),
        [said]
    );
    assert_eq!(
        asked(&home, "SELECT state, revision FROM tasks").await,
        ["open 2"]
    );
    let made = home
        .ledger
        .write(None, |writing| task(writing, "task_2", TaskState::Done))
        .await;
    assert!(matches!(made, Err(WriteError::Forbidden(_))));
    assert_eq!(heard.take().len(), 1);
}

#[tokio::test]
async fn makes_a_forbidden_move_all_the_same_in_a_release() {
    let home = home(MovePolicy::release()).await;
    let revision = home
        .ledger
        .write(None, |writing| {
            task(writing, "task_1", TaskState::Open)?;
            let edge = Move {
                to: TaskState::Draft,
                set: set!("tasks"; "title" => "Back".to_owned()),
                by: "Tests.move",
            };
            move_task(writing, &whole("task_1"), edge)
        })
        .await
        .unwrap();
    assert_eq!(revision, 2);
    assert_eq!(
        asked(&home, "SELECT state, title FROM tasks").await,
        ["draft Back"]
    );
}

#[tokio::test]
async fn refuses_a_write_inside_a_read_and_a_revision_gone_by() {
    let home = home(MovePolicy::refusing()).await;
    let wrote = home
        .ledger
        .write(None, |writing| {
            writing.read(|connection| {
                Ok::<_, WriteError>(connection.execute("UPDATE projects SET name = 'x'", [])?)
            })
        })
        .await;
    assert!(matches!(wrote, Err(WriteError::WroteInARead)));
    let bumped = home
        .ledger
        .write(None, |writing| {
            writing.run(sql!("UPDATE projects SET name = ?1"), ["Books"])?;
            assert_eq!(writing.bump(Table::Projects, PROJECT, 1)?, 2);
            writing.bump(Table::Projects, PROJECT, 1)
        })
        .await;
    assert!(matches!(
        bumped,
        Err(WriteError::RevisionConflict { actual: 2, .. })
    ));
    let made = home.ledger.making().id::<kinds::Task>().unwrap();
    assert!(made.starts_with("task_"));
}
