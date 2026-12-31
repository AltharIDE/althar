//! A coordinator's conversation forgotten (packages/runtime/tests/store/threads/clearChat.test.ts, "forgetting the
//! coordinator's conversation"): its session ends, what was said and what waits goes, and the next session starts without it.

use althar_record::Envelope;
use althar_rt_store::live::TurnStopper;
use futures_util::poll;
use serde_json::json;

use crate::support::{COORDINATOR, Runtime, signal, until};
use crate::{coordinators, hello};

const SESSIONS: &str = "SELECT state FROM provider_sessions ORDER BY rowid";
const INPUTS: &str = "SELECT body, state FROM user_inputs ORDER BY sequence";
const ITEMS: &str = "SELECT kind FROM thread_items ORDER BY sequence";
const TITLES: &str =
    "SELECT json_extract(content, '$.title') FROM thread_items WHERE kind = 'notice'";

const STOPS: &str =
    "SELECT count(*) FROM record_events WHERE type = 'provider_session.stop_requested'";

/// What a press of the person's is asked for, as the thread keeps it.
const ASK: &str = r#"INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, created_at)
    SELECT 'item_0000000000000000000000000000000a', project_id, thread_id, max(sequence) + 1, 'task_ask', '{"state":"open"}', created_at
    FROM thread_items"#;

/// Forgets it, in this command of the person's.
async fn forget(runtime: &Runtime, command_id: &str) {
    let envelope = Envelope {
        command_id: command_id.to_owned(),
        command_type: "thread.forget_conversation",
        ..hello("").envelope
    };
    let forgotten = runtime.sessions().forget(envelope, COORDINATOR);
    runtime.as_time_goes(forgotten).await.unwrap();
    runtime.settled().await;
}

async fn told(runtime: &Runtime, body: &str, answer: &str, turns: usize) {
    let said = json!([{ "say": answer }]);
    runtime.script.then("coordinator", said);
    coordinators(runtime).say(hello(body)).await.unwrap();
    runtime.turns(turns).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn its_session_ends_and_nothing_said_or_waiting_reaches_the_next() {
    let runtime = Runtime::with_services().await;
    // With nothing said, there is nothing to forget.
    forget(&runtime, "cmd_00000000000000000000000000000f01").await;
    assert_eq!(runtime.rows(ITEMS), "[]");
    told(&runtime, "The word is Zebra", "Kept.", 1).await;
    // Said with no agent there, it waits.
    runtime
        .sessions()
        .stop(COORDINATOR, TurnStopper::Person)
        .await
        .unwrap();
    let waits = runtime.sessions().send(hello("Stale words")).await;
    waits.unwrap();
    let command = "cmd_00000000000000000000000000000f02";
    forget(&runtime, command).await;
    let inputs = r#"[["The word is Zebra","delivered"],["Stale words","withdrawn"]]"#;
    assert_eq!(runtime.rows(INPUTS), inputs);
    assert_eq!(runtime.rows(ITEMS), r#"[["notice"]]"#);
    assert_eq!(runtime.rows(TITLES), r#"[["Fresh session"]]"#);

    told(&runtime, "Where were we?", "At the start.", 2).await;
    let prompt = runtime.script.played().prompts.last().unwrap().clone();
    assert!(prompt.contains("Where were we?"));
    assert!(!prompt.contains("Zebra") && !prompt.contains("Stale words"));
    // Asked for again, as where its answer was lost: what was said since stays, and its session goes on.
    forget(&runtime, command).await;
    let items = r#"[["notice"],["user_message"],["agent_message"]]"#;
    assert_eq!(runtime.rows(ITEMS), items);
    let sessions = r#"[["completed"],["active"]]"#;
    assert_eq!(runtime.rows(SESSIONS), sessions);

    // Forgotten with its session on it, that ends too.
    forget(&runtime, "cmd_00000000000000000000000000000f03").await;
    assert!(runtime.sessions().on(COORDINATOR).is_none());
    let sessions = r#"[["completed"],["completed"]]"#;
    assert_eq!(runtime.rows(SESSIONS), sessions);
    assert_eq!(runtime.rows(ITEMS), r#"[["notice"]]"#);
}

/// Forgets it as its agent's process stands still, so its session can't end yet; `meanwhile` is done then.
async fn forgetting(runtime: &Runtime, meanwhile: impl AsyncFnOnce()) {
    let running = runtime.sessions().on(COORDINATOR).unwrap();
    let pid = running.process.as_ref().unwrap().pid;
    signal(pid, "-STOP");
    let envelope = Envelope {
        command_type: "thread.forget_conversation",
        ..hello("").envelope
    };
    let mut forget = Box::pin(runtime.sessions().forget(envelope, COORDINATOR));
    assert!(poll!(&mut forget).is_pending());
    until("its session is asked to stop", || {
        runtime.rows(STOPS) == "[[1]]"
    })
    .await;
    meanwhile().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["active"]]"#, "it still stops");
    signal(pid, "-CONT");
    runtime.as_time_goes(forget).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_said_as_its_session_stops_is_the_next_ones() {
    let runtime = Runtime::with_services().await;
    told(&runtime, "The word is Zebra", "Kept.", 1).await;
    let said = json!([{ "say": "In cents." }]);
    runtime.script.then("coordinator", said);
    let coordinators = coordinators(&runtime);
    let mut saying = Box::pin(coordinators.say(hello("What are amounts in?")));
    forgetting(&runtime, async || {
        let kept = until("it is kept", || runtime.rows(INPUTS).contains("amounts"));
        tokio::select! {
            _ = &mut saying => panic!("no agent can start yet"),
            () = kept => {}
        }
    })
    .await;
    runtime.as_time_goes(saying).await.unwrap();
    runtime.turns(2).await;
    let inputs = r#"[["The word is Zebra","delivered"],["What are amounts in?","delivered"]]"#;
    assert_eq!(runtime.rows(INPUTS), inputs);
    // Read by the new session, they stand under the line it begins at.
    let items = r#"[["notice"],["user_message"],["agent_message"]]"#;
    assert_eq!(runtime.rows(ITEMS), items);
    let sessions = r#"[["completed"],["active"]]"#;
    assert_eq!(runtime.rows(SESSIONS), sessions);
    let prompt = runtime.script.played().prompts.last().unwrap().clone();
    assert!(prompt.contains("What are amounts in?") && !prompt.contains("Zebra"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_open_as_it_was_asked_stays_and_starts_nothing() {
    let runtime = Runtime::with_services().await;
    told(&runtime, "The word is Zebra", "Kept.", 1).await;
    let beside = &runtime.home.beside;
    beside.execute_batch(ASK).unwrap();
    forgetting(&runtime, async || {
        let settled = "UPDATE thread_items SET content = json_set(content, '$.state', 'done') WHERE kind = 'task_ask'";
        beside.execute_batch(settled).unwrap();
    })
    .await;
    runtime.settled().await;
    assert_eq!(runtime.rows(ITEMS), r#"[["task_ask"],["notice"]]"#);
    assert_eq!(runtime.rows(SESSIONS), r#"[["completed"]]"#);
}
