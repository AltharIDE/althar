//! Threads whose agents this runtime can't run yet: nothing starts there, nothing is said to them, and what waits there
//! goes on waiting for a runtime that can.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_rt_sessions::sessions::ports::MayRun;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::{BoxFuture, FutureExt as _, ready};
use serde_json::json;

use crate::common::support::home::THREAD;
use crate::support::{Runtime, asked, message};

const INPUTS: &str = "SELECT body, state FROM user_inputs ORDER BY sequence";
const NOTICES: &str = "SELECT 1 FROM thread_items WHERE kind = 'notice'";

/// No thread, while it is set.
#[derive(Default)]
pub struct None(pub AtomicBool);

impl MayRun for None {
    fn may_run<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<(), ActError>> {
        let set = self.0.load(Ordering::SeqCst);
        ready(if set {
            Err(ActError::owed("a part"))
        } else {
            Ok(())
        })
        .boxed()
    }
}

fn is_owed(error: &ActError) -> bool {
    matches!(error, ActError::Read(ReadError::Owed("a part")))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_starts_or_is_said_where_an_agent_cannot_run_yet_and_what_waits_goes_on_waiting() {
    let none = Arc::<None>::default();
    let runtime = Runtime::where_it_may(none.clone()).await;
    runtime.script.then("lead", json!([{ "say": "Ready." }]));
    runtime.lead().await;
    runtime.turns(1).await;
    let runtime = runtime.restart().await;
    runtime.sends(message(THREAD, "Fix it")).await;
    let runtime = runtime.restart().await;

    none.0.store(true, Ordering::SeqCst);
    runtime.sessions().recover_queued();
    runtime.settled().await;
    let refused = runtime.sessions().send(message(THREAD, "Hello")).await;
    assert!(is_owed(&refused.unwrap_err()));
    let refused = runtime.sessions().start(asked("codex")).await.unwrap_err();
    assert!(!refused.said && refused.error.to_string().contains("a part"));
    assert!(runtime.sessions().all().is_empty());
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued"]]"#);
    assert_eq!(runtime.rows(NOTICES), "[]");

    none.0.store(false, Ordering::SeqCst);
    let runtime = runtime.restart().await;
    runtime.sessions().recover_queued();
    runtime.turns(2).await;
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered"]]"#);
}
