//! A coordinator whose account runs out of usage: another agent takes its thread over where the project moves its work on,
//! and gives it back; otherwise what the person said waits for the reset, over a restart too.

use std::time::Duration;

use althar_record::Writing;
use althar_rt_coordinator::out_of_usage::{OutOfUsage, Parts};
use althar_rt_place::policy::revisions::{Policies, Reviser};
use althar_rt_sessions::sessions::Asked;
use althar_rt_store::{ActError, Reads};
use althar_wire::generated::UsageLimit;
use serde_json::json;

use crate::support::{COORDINATOR, PERSON, Runtime, asked, until};
use crate::{coordinators, hello};

const PROJECT: &str = "proj_00000000000000000000000000000001";
const SESSIONS: &str = "SELECT agent_id, state FROM provider_sessions ORDER BY rowid";
const INPUTS: &str = "SELECT body, state FROM user_inputs ORDER BY sequence";
const NOTICES: &str = "SELECT json_extract(content, '$.title') FROM thread_items WHERE kind = 'notice' ORDER BY rowid";

fn policies(runtime: &Runtime) -> Policies {
    let ledger = runtime.home.ledger.clone();
    let reads = Reads::new(ledger.store().clone());
    Policies::new(ledger, reads, runtime.now.launch.instance.clone())
}

/// What follows of a coordinator's turns, in this launch.
async fn follows(runtime: &Runtime) {
    let home = &runtime.home;
    let out = OutOfUsage::new(Parts {
        sessions: runtime.sessions().clone(),
        agents: runtime.now.services.clone().unwrap(),
        policies: policies(runtime),
        ledger: home.ledger.clone(),
        reads: Reads::new(home.ledger.store().clone()),
    });
    let follow_ups = &runtime.now.follow_ups;
    coordinators(runtime).follow(follow_ups, &home.scope);
    out.follow(follow_ups, &home.scope);
    follow_ups.resume().await;
    out.begin(&home.background, &home.scope);
}

/// The coordinator, on Codex, whose first turn is over.
async fn led() -> Runtime {
    let runtime = Runtime::followed().await;
    follows(&runtime).await;
    runtime.sends(hello("Hello")).await;
    let asking = Asked {
        thread_id: COORDINATOR.to_owned(),
        ..asked("codex")
    };
    runtime.sessions().start(asking).await.unwrap();
    runtime.turns(1).await;
    runtime
}

/// What a usage limit does in the project.
async fn does(runtime: &Runtime, limit: UsageLimit) {
    let instance = runtime.now.launch.instance.clone();
    let set = move |writing: &Writing<'_>| {
        let reviser = Reviser {
            instance: &instance,
            actor_id: PERSON,
        };
        reviser.set_usage_limit(writing, PROJECT, limit)
    };
    let set: Result<(), ActError> = runtime.home.ledger.write(None, set).await;
    set.unwrap();
}

/// The hour goes by after which a limit whose reset wasn't said is tried again.
async fn an_hour_goes(runtime: &Runtime) {
    runtime.home.clock.advance(Duration::from_secs(3600)).await;
}

async fn soon(runtime: &Runtime, what: &str, done: impl FnMut() -> bool) {
    runtime.as_time_goes(until(what, done)).await;
    runtime.settled().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_coordinator_out_of_usage_is_stood_in_for_and_takes_its_thread_back() {
    let runtime = led().await;
    let script = &runtime.script;
    script.then("coordinator", json!([{ "fail": "usage-limit" }]));
    script.then("coordinator", json!([{ "say": "Cents." }]));
    runtime.sends(hello("What are amounts in?")).await;
    assert_eq!(
        runtime.turns(3).await,
        ["completed", "failed:usage_limit", "completed"]
    );
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","superseded"],["claude-code","active"]]"#
    );
    let said = runtime.rows(NOTICES);
    assert!(said.contains("is out of usage"), "{said}");
    // It has usage again: it leads from the next turn.
    an_hour_goes(&runtime).await;
    soon(&runtime, "it leads again", || {
        runtime.rows(NOTICES).contains("leads again")
            || runtime.rows(NOTICES).contains("takes over again")
    })
    .await;
    runtime.sends(hello("And rates?")).await;
    runtime.turns(4).await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","superseded"],["claude-code","superseded"],["codex","active"]]"#
    );
    // Nothing the turns' ends owed is left.
    let owed = "SELECT count(*) FROM work_items WHERE state <> 'done'";
    assert_eq!(runtime.rows(owed), "[[0]]");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn where_a_project_waits_what_was_said_goes_once_there_is_usage_again() {
    let runtime = led().await;
    does(&runtime, UsageLimit::Wait).await;
    let script = &runtime.script;
    script.then("coordinator", json!([{ "fail": "usage-limit" }]));
    runtime.sends(hello("What are amounts in?")).await;
    runtime.turns(2).await;
    runtime.sends(hello("And rates?")).await;
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","active"]]"#);
    let said = runtime.rows(NOTICES);
    assert!(said.contains("The waiting work resumes when usage is available."), "{said}");
    an_hour_goes(&runtime).await;
    runtime.turns(3).await;
    assert!(!runtime.rows(INPUTS).contains("queued"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_waits_for_usage_as_althar_quits_goes_at_the_reset_in_the_next_launch() {
    let runtime = led().await;
    does(&runtime, UsageLimit::Wait).await;
    let script = &runtime.script;
    script.then("coordinator", json!([{ "fail": "usage-limit" }]));
    runtime.sends(hello("What are amounts in?")).await;
    runtime.turns(2).await;
    runtime.sends(hello("And rates?")).await;
    runtime.settled().await;
    let runtime = runtime.restart().await;
    follows(&runtime).await;
    runtime.sessions().recover_queued();
    runtime.settled().await;
    assert!(runtime.rows(INPUTS).contains(r#"["And rates?","queued"]"#));
    an_hour_goes(&runtime).await;
    runtime.turns(3).await;
    assert!(!runtime.rows(INPUTS).contains("queued"));
}
