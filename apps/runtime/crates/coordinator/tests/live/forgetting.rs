//! A coordinator's conversation forgotten (packages/runtime/tests/store/threads/clearChat.test.ts, "forgetting the
//! coordinator's conversation"): its session ends, what was said and what waits goes, and the next session starts without it.

use althar_record::Envelope;
use serde_json::json;

use crate::support::{COORDINATOR, Runtime};
use crate::{coordinators, hello};

const SESSIONS: &str = "SELECT state FROM provider_sessions ORDER BY rowid";
const INPUTS: &str = "SELECT body, state FROM user_inputs ORDER BY sequence";
const ITEMS: &str = "SELECT kind FROM thread_items ORDER BY sequence";
const TITLES: &str =
    "SELECT json_extract(content, '$.title') FROM thread_items WHERE kind = 'notice'";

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
    runtime.sessions().stop(COORDINATOR).await.unwrap();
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
