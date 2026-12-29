//! A turn undone, held to the TypeScript's (packages/runtime/tests/sessions/turns/undoVectors.test.ts): what goes back,
//! what is refused, and what the record then holds. And that a store that fails, or a caller that goes, leaves the files
//! and the conversation agreeing (turnUndo.test.ts and turnUndoSafety.test.ts).
#![cfg(unix)]

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::{Envelope, WriteError, fields};
use althar_rt_sessions::turns::checkpoints::{Checkpoints, UndoError};
use althar_rt_sessions::turns::undo::{TurnUndo, Undone};
use althar_rt_store::{ActError, ReadError, Reads};

use common::place::{git, json, same};
use common::repositories::{make, make_all};
use common::support::home::{Home, PERSON, PROJECT, THREAD, list, text};
use common::support::{Vector, vectors};
use common::{home, instance};

struct Case {
    home: Home,
    input: Json,
    checkpoints: Checkpoints,
    undo: Arc<TurnUndo>,
    app: PathBuf,
}

fn id_of(prefix: &str, n: &Json) -> String {
    let n: i64 = n.text().parse().unwrap();
    format!("{prefix}_{n:032x}")
}

impl Case {
    /// The store and repository a case says, its turns over.
    async fn of(input: Json) -> Self {
        let home = home(&input, &input);
        make_all(&home, &input);
        let checkpoints = Checkpoints {
            reads: Reads::new(home.ledger.store().clone()),
            ledger: home.ledger.clone(),
            git: git(),
            device_id: instance().device_id,
        };
        let (background, scope) = (home.background.clone(), Arc::clone(&home.scope));
        let undo = TurnUndo::over(checkpoints.clone(), background, scope);
        let app = home.folder.join("app");
        let case = Self {
            home,
            checkpoints,
            undo: Arc::new(undo),
            app,
            input,
        };
        for turn in list(case.input.get("turns")) {
            case.turn(turn).await;
        }
        for row in list(case.home.placed(&case.input).get("rows")) {
            case.write(text(row));
        }
        case.made(case.input.get("since"));
        case
    }

    fn write(&self, statement: &str) {
        self.home.beside.execute_batch(statement).unwrap();
    }

    fn made(&self, steps: Option<&Json>) {
        make(&self.app, steps.unwrap_or(&Json::List(Vec::new())));
    }

    async fn turn(&self, turn: &Json) {
        let n: i64 = turn.get("n").unwrap().text().parse().unwrap();
        let id = format!("turn_{n:032x}");
        let requested = format!("2026-11-02T08:59:{:02}.000Z", n * 10);
        self.write(&format!(
            "INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, state, requested_at)
            VALUES ('{id}', '{PROJECT}', '{THREAD}', 'sess_00000000000000000000000000000001', 1, 'completed', '{requested}')"
        ));
        for (position, took) in list(turn.get("takes")).iter().enumerate() {
            let (input, position) = (id_of("input", took), position + 1);
            self.write(&format!(
                "INSERT INTO turn_delivery_inputs (project_id, delivery_id, user_input_id, position)
                VALUES ('{PROJECT}', '{id}', '{input}', {position})"
            ));
        }
        self.made(turn.get("before"));
        self.checkpoints.before_turn(THREAD, &id).await.unwrap();
        self.made(turn.get("edits"));
        self.checkpoints.after_turn(&id).await.unwrap();
    }

    fn asked(ask: &Json) -> (Envelope, String) {
        let item_id = id_of("item", ask.get("item").unwrap());
        let envelope = Envelope {
            command_id: id_of("cmd", ask.get("command").unwrap()),
            command_type: "thread.undo_turn",
            actor_id: PERSON.to_owned(),
            on_behalf_of: None,
            device_id: instance().device_id,
            aggregate_id: None,
            payload: fields! { "itemId" => item_id.clone() },
        };
        (envelope, item_id)
    }

    fn first_ask(&self) -> (Envelope, String) {
        Self::asked(&list(self.input.get("asks"))[0])
    }

    fn total(&self) -> String {
        std::fs::read_to_string(self.app.join("src/total.ts")).unwrap()
    }

    fn one(&self, query: &str) -> String {
        self.home.read(query).text()
    }
}

fn answer(given: Result<Undone, UndoError>) -> Json {
    let refused = match given {
        Ok(undone) => return json(&undone),
        Err(UndoError::Act(ActError::Refused(code))) => *code,
        Err(UndoError::Act(ActError::Read(ReadError::Unreadable { .. }))) => {
            return fields! { "failed" => "SchemaError" };
        }
        Err(UndoError::Act(ActError::Write(WriteError::CommandIdReused { .. }))) => {
            return fields! { "failed" => "CommandIdReused" };
        }
        Err(other) => panic!("{other}"),
    };
    let ErrorCode::UndoRefused { why, files } = refused else {
        panic!("{refused:?}")
    };
    fields! { "why" => why.as_str(), "files" => files }
}

/// Rows with the JSON a receipt keeps read, whose fields' order is each runtime's own.
fn receipts_read(rows: &Json) -> Json {
    let read = |row: &Json| {
        let mut row = list(Some(row)).to_vec();
        if let Some(Json::Text(result)) = row.pop() {
            row.push(Json::parse(&result).unwrap());
        }
        Json::List(row)
    };
    Json::List(list(Some(rows)).iter().map(read).collect())
}

#[tokio::test]
async fn a_turn_is_undone_as_the_typescript_undoes_it() {
    for Vector {
        name,
        input,
        output,
    } in vectors("undo.json")
    {
        let case = Case::of(input).await;
        let mut answers = Vec::new();
        for ask in list(case.input.get("asks")) {
            if let Err(error) = case.undo.recover(THREAD).await {
                answers.push(answer(Err(error)));
                continue;
            }
            let (envelope, item_id) = Case::asked(ask);
            answers.push(answer(case.undo.undo(envelope, &item_id).await));
        }
        let theirs = |part: &str| output.get(part).unwrap_or_else(|| panic!("{name}: {part}"));
        same(
            &name,
            &case.home.said(&Json::List(answers)),
            theirs("answers"),
        );
        let looked = list(case.input.get("looked")).iter();
        let files = looked.map(|path| {
            let words = std::fs::read_to_string(case.app.join(text(path)));
            words.map_or(Json::Null, Json::from)
        });
        same(&name, &Json::List(files.collect()), theirs("files"));
        for (part, mine) in case.home.rows(case.input.get("reads").unwrap()) {
            let (mine, kept) = (case.home.said(&mine), theirs("rows").get(&part).unwrap());
            let at = format!("{name}: {part}");
            if part == "receipts" {
                same(&at, &receipts_read(&mine), &receipts_read(kept));
            } else {
                same(&at, &mine, kept);
            }
        }
    }
}

async fn a_turn() -> Case {
    let mut all = vectors("undo.json").into_iter();
    let found = all.find(|vector| vector.name == "a turn, and asked again");
    Case::of(found.unwrap().input).await
}

const BEFORE: &str = "export const total = 1\n";
const AFTER: &str = "export const total = 2\n";

#[tokio::test]
async fn files_go_back_as_they_were_where_the_conversation_cannot_be_written_and_it_can_be_asked_again()
 {
    let case = a_turn().await;
    let (envelope, item_id) = case.first_ask();
    case.write(
        "CREATE TRIGGER block_undo BEFORE UPDATE OF undone_at ON thread_items
        WHEN NEW.undone_at IS NOT NULL BEGIN SELECT RAISE(ABORT, 'store write failed'); END",
    );
    let failed = case.undo.undo(envelope.clone(), &item_id).await;
    assert!(
        matches!(failed, Err(UndoError::Act(ActError::Write(_)))),
        "{failed:?}"
    );
    assert_eq!(case.total(), AFTER);
    let undone = "SELECT count(*) FROM thread_items WHERE undone_at IS NOT NULL";
    assert_eq!(case.one(undone), "[[0]]");
    let state = "SELECT state FROM turn_undo_recoveries";
    assert_eq!(case.one(state), r#"[["recovered"]]"#);
    assert_eq!(case.one("SELECT count(*) FROM command_receipts"), "[[0]]");
    case.write("DROP TRIGGER block_undo");
    let undone = case.undo.undo(envelope, &item_id).await.unwrap();
    assert_eq!((undone.restored, case.total().as_str()), (2, BEFORE));
}

#[tokio::test]
async fn an_undo_whose_caller_goes_is_done_to_its_end() {
    let case = a_turn().await;
    let (envelope, item_id) = case.first_ask();
    {
        let undoing = case.undo.undo(envelope, &item_id);
        tokio::pin!(undoing);
        // Asked for, and let go of at once.
        assert!(futures_util::poll!(&mut undoing).is_pending());
    }
    case.home.background.settled().await;
    assert_eq!(case.total(), BEFORE);
    let state = "SELECT state FROM turn_undo_recoveries";
    assert_eq!(case.one(state), r#"[["completed"]]"#);
}

#[tokio::test]
async fn a_command_asked_twice_at_once_undoes_once() {
    let case = a_turn().await;
    let (envelope, item_id) = case.first_ask();
    let (one, other) = tokio::join!(
        case.undo.undo(envelope.clone(), &item_id),
        case.undo.undo(envelope, &item_id)
    );
    assert_eq!(one.unwrap(), other.unwrap());
    let version = format!("SELECT conversation_version FROM threads WHERE id = '{THREAD}'");
    assert_eq!(case.one(&version), "[[2]]");
}

#[tokio::test]
async fn an_undo_that_was_interrupted_is_put_back_once() {
    let case = a_turn().await;
    let (envelope, item_id) = case.first_ask();
    case.undo.undo(envelope, &item_id).await.unwrap();
    // As the store stands where Althar went down with the files back and the conversation not written.
    case.write("UPDATE turn_undo_recoveries SET state = 'prepared'");
    case.undo.recover(THREAD).await.unwrap();
    assert_eq!(case.total(), AFTER);
    std::fs::write(case.app.join("src/total.ts"), "Work since\n").unwrap();
    case.undo.recover(THREAD).await.unwrap();
    assert_eq!(case.total(), "Work since\n");
}

#[tokio::test]
async fn a_project_being_removed_keeps_nothing_of_the_turns_end() {
    let case = a_turn().await;
    let (turn, after) = ("turn_00000000000000000000000000000001", "refs/althar/chat");
    let refs = || common::repositories::run_git(&case.app, &["for-each-ref", after]);
    case.write("UPDATE projects SET archived_at = '2026-11-02T09:00:00.000Z'");
    std::fs::write(case.app.join("late.txt"), "Late").unwrap();
    let before = refs();
    case.checkpoints.after_turn(turn).await.unwrap();
    assert_eq!(refs(), before);
}
