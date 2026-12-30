//! A session at rest whose context is full (packages/runtime/tests/sessions/briefs/leadHandover.test.ts): its agent is asked
//! to compact it, once, and goes on with the thread.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::chats::prompts;
use crate::going_wrong::{SESSIONS, led};

const MINUTE: Duration = Duration::from_secs(60);

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_full_context_at_rest_is_compacted_once() {
    let runtime = led(&Arc::default()).await;
    // With no turn written, the fake says how full its context is.
    runtime.say("Read it all [context:85]").await;
    runtime.turns(2).await;
    runtime.goes_by(59 * MINUTE).await;
    assert_eq!(prompts(&runtime).len(), 2);
    runtime.home.clock.advance(2 * MINUTE).await;
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "completed", "completed"]);
    assert_eq!(prompts(&runtime)[2], "/compact");
    // It holds less now: nothing is asked of it again, and its next turn is the person's.
    runtime.goes_by(120 * MINUTE).await;
    assert_eq!(prompts(&runtime).len(), 3);
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    runtime.say("Now fix it").await;
    runtime.turns(4).await;
    assert!(prompts(&runtime)[3].contains("Now fix it"));
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","active"]]"#);
}
