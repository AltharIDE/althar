//! A turn undone from its message: its session is stopped first, its worktree goes back, and what was said is given back;
//! never as a turn runs, and never over a file nobody's turn wrote.

use std::path::PathBuf;
use std::sync::Arc;

use althar_kit::errors::{ErrorCode, UndoRefusedWhy};
use althar_record::Envelope;
use althar_rt_sessions::turns::checkpoints::UndoError;
use althar_rt_sessions::turns::undo::Undone;
use althar_rt_store::ActError;
use althar_rt_store::live::TurnStopper;
use serde_json::json;

use crate::common::support::home::THREAD;
use crate::going_wrong::{INPUTS, SESSIONS, led};
use crate::support::{Runtime, message, until};
use crate::turns::at_work;

/// The person's message that says so.
const ITEM: &str =
    "SELECT id FROM thread_items WHERE kind = 'user_message' ORDER BY sequence LIMIT 1";

impl Runtime {
    fn app(&self) -> PathBuf {
        self.home.folder.join("app")
    }

    fn has(&self, file: &str) -> bool {
        self.app().join(file).exists()
    }

    /// The first thing the person said, as its item.
    fn first_said(&self) -> String {
        let said = self.home.beside.query_row(ITEM, [], |row| row.get(0));
        said.unwrap()
    }

    async fn undoes(&self, envelope: Envelope) -> Result<Undone, UndoError> {
        let item = self.first_said();
        self.sessions().undo_turn(envelope, &item).await
    }
}

fn undo() -> Envelope {
    Envelope {
        command_type: "thread.undo_turn",
        ..message(THREAD, "").envelope
    }
}

fn refused(undone: Result<Undone, UndoError>) -> UndoRefusedWhy {
    match undone.unwrap_err() {
        UndoError::Act(ActError::Refused(code)) => match *code {
            ErrorCode::UndoRefused { why, .. } => why,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// A thread whose lead committed `notes.md` in the turn it was asked to.
async fn worked() -> Runtime {
    let runtime = led(&Arc::default()).await;
    let app = runtime.app();
    std::fs::write(app.join(".gitignore"), ".env\n").unwrap();
    std::fs::write(app.join(".env"), "KEPT=here\n").unwrap();
    let work = json!([{ "commit": "notes.md" }, { "say": "Written." }]);
    runtime.script.then("lead", work);
    runtime.say("Write notes").await;
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
    assert!(runtime.has("notes.md"));
    runtime
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_undone_stops_its_session_and_gives_back_what_was_said() {
    let runtime = worked().await;
    let asked = undo();
    let undone = runtime.undoes(asked.clone()).await.unwrap();
    assert_eq!(
        (undone.prompt.as_str(), undone.restored),
        ("Write notes", 1)
    );
    assert!(!runtime.has("notes.md"));
    assert!(runtime.has(".env") && runtime.has(".gitignore"));
    assert_eq!(runtime.rows(INPUTS), r#"[["Write notes","withdrawn",0]]"#);
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","completed"]]"#);
    let stopped = "SELECT json_extract(payload, '$.reason') FROM record_events WHERE type = 'provider_session.completed'";
    assert_eq!(runtime.rows(stopped), r#"[["stopped"]]"#);
    // Asked again, it is answered as it was, and nothing more is undone.
    assert_eq!(runtime.undoes(asked).await.unwrap(), undone);
    // Its agent starts again, told nothing of what was undone.
    runtime.script.then("lead", json!([{ "say": "Hello." }]));
    runtime.script.then("lead", json!([{ "say": "Again." }]));
    assert!(runtime.sessions().start_last(THREAD).await.unwrap());
    runtime.say("Write a title").await;
    let has_it =
        || (runtime.script.played().prompts.iter()).any(|told| told.contains("Write a title"));
    runtime.as_time_goes(until("it is told", has_it)).await;
    let told = runtime.script.played().prompts[2..].join("\n");
    assert!(
        told.contains("Write a title") && !told.contains("Write notes"),
        "{told}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_undo_as_a_turn_runs_is_refused_and_the_turn_goes_on() {
    let runtime = worked().await;
    let work = json!([{ "steered": "takes" }]);
    runtime.script.then("lead", work);
    runtime.say("And more").await;
    at_work(&runtime, 3).await;
    assert_eq!(
        refused(runtime.undoes(undo()).await),
        UndoRefusedWhy::StopFirst
    );
    assert!(runtime.has("notes.md"));
    let stopper = Some(TurnStopper::Person);
    (runtime.sessions().interrupt(THREAD, stopper, true).await).unwrap();
    assert_eq!(
        runtime.turns(3).await,
        ["completed", "completed", "interrupted"]
    );
    // Between turns, it goes back past every turn since.
    let undone = runtime.undoes(undo()).await.unwrap();
    assert_eq!(undone.prompt, "Write notes\n\nAnd more");
    assert!(!runtime.has("notes.md"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_undo_refused_over_a_file_edited_since_leaves_it_and_the_thread() {
    let runtime = worked().await;
    std::fs::write(runtime.app().join("notes.md"), "Mine\n").unwrap();
    assert_eq!(
        refused(runtime.undoes(undo()).await),
        UndoRefusedWhy::Edited
    );
    let notes = std::fs::read_to_string(runtime.app().join("notes.md"));
    assert_eq!(notes.unwrap(), "Mine\n");
    assert_eq!(runtime.rows(INPUTS), r#"[["Write notes","delivered",0]]"#);
    // Its thread is free again: what is said goes on.
    runtime.script.then("lead", json!([{ "say": "Hello." }]));
    runtime.script.then("lead", json!([{ "say": "Again." }]));
    assert!(runtime.sessions().start_last(THREAD).await.unwrap());
    runtime.say("Go on").await;
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Write notes","delivered",0],["Go on","delivered",0]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_starts_on_a_thread_until_an_undo_cut_short_is_put_right() {
    let runtime = worked().await;
    runtime.sessions().stop(THREAD).await.unwrap();
    let cut = format!(
        "INSERT INTO turn_undo_recoveries (command_id, thread_id, plans, state) VALUES ('cut', '{THREAD}', '[]', 'prepared')"
    );
    runtime.home.beside.execute_batch(&cut).unwrap();
    assert!(runtime.sessions().start_last(THREAD).await.is_err());
    // An undo asked for there puts it right first.
    assert_eq!(runtime.undoes(undo()).await.unwrap().restored, 1);
    runtime.script.then("lead", json!([{ "say": "Hello." }]));
    assert!(runtime.sessions().start_last(THREAD).await.unwrap());
}
