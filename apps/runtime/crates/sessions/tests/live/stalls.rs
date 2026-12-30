//! Turns that show no sign of work, over real agents (packages/runtime/tests/sessions/stalls.test.ts): stopped and told to
//! carry on, started afresh, then stopped for good, each said in the thread.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use althar_agents::connection::Decided;
use althar_rt_sessions::stalls::watch::GiveUp;
use althar_rt_sessions::stalls::{StallOptions, StallParts, Stalls, Steps};
use althar_rt_store::Reads;
use althar_rt_store::live::LiveEvent;
use futures_util::future::{BoxFuture, FutureExt as _, ready};
use serde_json::json;

use crate::chats::prompts;
use crate::common::support::home::THREAD;
use crate::going_wrong::{SESSIONS, led};
use crate::support::{Runtime, runs, until};
use crate::turns::at_work;

const TURNS: &str = "SELECT d.state, (SELECT json_extract(e.payload, '$.stoppedBy') FROM record_events e
    WHERE e.aggregate_id = d.id AND json_extract(e.payload, '$.stoppedBy') IS NOT NULL LIMIT 1) FROM turn_deliveries d ORDER BY d.rowid";
const SAID: &str = "SELECT json_extract(content, '$.title'), json_extract(content, '$.description'), json_extract(content, '$.role')
    FROM thread_items WHERE kind = 'notice' ORDER BY sequence";
const MINUTE: Duration = Duration::from_secs(60);

/// No thread is a step's: what the watch has heard, kept, as it hears a turn begin or a call open only after the record says so.
#[derive(Default)]
struct Heard {
    turns: AtomicUsize,
    calls: AtomicUsize,
}

impl Steps for Heard {
    fn needs_person<'a>(&'a self, _: &'a GiveUp) -> BoxFuture<'a, bool> {
        ready(false).boxed()
    }

    fn heard<'a>(&'a self, event: &'a LiveEvent) -> BoxFuture<'a, ()> {
        match event {
            LiveEvent::TurnStarted(_) => self.turns.fetch_add(1, Ordering::SeqCst),
            LiveEvent::AttentionNeeded(_) => self.calls.fetch_add(1, Ordering::SeqCst),
            _ => 0,
        };
        ready(()).boxed()
    }
}

/// The task's lead at rest, watched, its agent's process never at work.
async fn watched() -> (Runtime, Arc<Heard>) {
    let heard = Arc::<Heard>::default();
    let runtime = led(&Arc::default()).await;
    let home = &runtime.home;
    let parts = StallParts {
        live: runtime.now.live.clone(),
        reads: Reads::new(home.ledger.store().clone()),
        ledger: home.ledger.clone(),
        background: home.background.clone(),
        scope: Arc::new(home.scope.child()),
        sessions: Arc::new(runtime.sessions().clone()),
        steps: heard.clone(),
    };
    let options = StallOptions {
        cpu_of: Arc::new(|_| ready(HashMap::new()).boxed()),
        ..StallOptions::default()
    };
    Stalls::watch(parts, options);
    (runtime, heard)
}

async fn is_heard(runtime: &Runtime, what: &AtomicUsize, count: usize) {
    let hears = until("the watch hears", || what.load(Ordering::SeqCst) >= count);
    runtime.as_time_goes(hears).await;
    runtime.settled().await;
}

/// The agent has that turn of its thread's, and the watch, which began after the first, follows it.
async fn its_turn(runtime: &Runtime, heard: &Heard, count: usize) {
    at_work(runtime, count).await;
    is_heard(runtime, &heard.turns, count - 1).await;
}

/// So many minutes go by, looked at as they do.
async fn goes_quiet(runtime: &Runtime, minutes: u32) {
    for _ in 0..minutes * 2 {
        runtime.goes_by(MINUTE / 2).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_quiet_turn_is_carried_on_then_started_afresh_then_stopped() {
    let (runtime, heard) = watched().await;
    for _ in 0..3 {
        runtime.script.then("lead", json!([{ "steered": "takes" }]));
    }
    runtime.say("Fix it").await;
    its_turn(&runtime, &heard, 2).await;
    goes_quiet(&runtime, 9).await;
    assert_eq!(runtime.rows(SAID), "[]");
    goes_quiet(&runtime, 2).await;
    its_turn(&runtime, &heard, 3).await;
    let told = prompts(&runtime)[2].clone();
    assert!(
        told.contains("showed no sign of work for 10 minutes"),
        "{told}"
    );
    assert!(
        told.contains("Carry on with the task from where it stands."),
        "{told}"
    );
    let one = runtime.sessions().on(THREAD).unwrap();
    assert_eq!(
        runtime.rows(TURNS),
        r#"[["completed",null],["interrupted","stall"],["delivered",null]]"#
    );
    goes_quiet(&runtime, 11).await;
    its_turn(&runtime, &heard, 4).await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","superseded"],["codex","active"]]"#
    );
    assert!(!runs(one.process.as_ref().unwrap().pid));
    // It has the person's words, and what was done, as it starts.
    let told = prompts(&runtime)[3].clone();
    assert!(told.contains("Fix it"), "{told}");
    goes_quiet(&runtime, 11).await;
    let stopped = until("it is stopped", || runtime.sessions().all().is_empty());
    runtime.as_time_goes(stopped).await;
    runtime.settled().await;
    assert_eq!(
        runtime.rows(SAID),
        json!([
            [
                "Codex went quiet for 10 minutes. Told it to carry on.",
                null,
                "aside"
            ],
            ["Codex went quiet again. Started it afresh.", null, null],
            [
                "Codex went quiet again after a fresh start. Stopped.",
                "Start the lead again to carry on.",
                null
            ],
        ])
        .to_string()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_waits_on_the_person_is_no_stall() {
    let (runtime, heard) = watched().await;
    runtime
        .script
        .then("lead", json!([{ "run": "npm publish" }, { "say": "Ran." }]));
    runtime.say("Run it").await;
    let call = runtime.waiting().await;
    is_heard(&runtime, &heard.calls, 1).await;
    goes_quiet(&runtime, 30).await;
    assert_eq!(runtime.rows(SAID), "[]");
    runtime.answers(&call, Decided::Allow).await;
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
}
