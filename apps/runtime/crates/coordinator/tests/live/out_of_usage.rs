//! A coordinator whose account runs out of usage: another agent takes its thread over where the project moves its work on,
//! and gives it back; otherwise what the person said waits for the reset, over a restart too.

use std::time::Duration;

use althar_record::Writing;
use althar_rt_place::agents::accounts::Add;
use althar_rt_place::policy::revisions::{Policies, Reviser};
use althar_rt_place::policy::rules::AccountRule;
use althar_rt_sessions::out_of_usage::{OutOfUsage, Parts};
use althar_rt_sessions::sessions::Asked;
use althar_rt_sessions::sessions::leading::Pick;
use althar_rt_store::live::TurnStopper;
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
        workers: None,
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_coordinator_out_of_usage_is_stood_in_for_and_takes_its_thread_back() {
    // From one still there, which had more to say, and from one let go of as it rested.
    takes_its_thread_back(false).await;
    takes_its_thread_back(true).await;
}

async fn takes_its_thread_back(rested: bool) {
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
    let taken =
        "Small on Codex ran out of usage. Claude Code takes over until Small on Codex is back.";
    assert!(said.contains(taken), "{said}");
    // It has usage again an hour later: it leads from the next turn.
    let mut turns = 3;
    for minutes in [25, 25, 11] {
        runtime.goes_by(Duration::from_secs(minutes * 60)).await;
        if !rested && turns < 5 {
            script.then("coordinator", json!([{ "say": "Go on." }]));
            runtime.sends(hello("Then?")).await;
            turns += 1;
            runtime.turns(turns).await;
        }
    }
    runtime.sends(hello("And rates?")).await;
    runtime.turns(turns + 1).await;
    let said = runtime.rows(NOTICES);
    assert!(said.contains("Small on Codex is back"), "{said}");
    let ended = if rested { "completed" } else { "superseded" };
    assert_eq!(
        runtime.rows(SESSIONS),
        format!(r#"[["codex","superseded"],["claude-code","{ended}"],["codex","active"]]"#)
    );
    // Nothing the turns' ends owed is left.
    runtime.settled().await;
    let owed =
        "SELECT kind, state, payload FROM work_items WHERE kind = 'turn_ended' AND state <> 'done'";
    assert_eq!(runtime.rows(owed), "[]");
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
    let waits = "Small on Codex ran out of usage. Your message waits until Small on Codex is back.";
    assert!(said.contains(waits), "{said}");
    let inputs = runtime.rows(INPUTS);
    assert!(inputs.contains(r#"["And rates?","queued"]"#), "{inputs}");
    an_hour_goes(&runtime).await;
    runtime.turns(3).await;
    assert!(!runtime.rows(INPUTS).contains("queued"));
}

/// A project that waits, whose coordinator ran out in the launch before this one, with a message waiting there.
async fn left_waiting() -> Runtime {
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
    runtime
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_waited_as_althar_quit_is_tried_by_the_next_launch_and_waits_again_where_it_must() {
    let runtime = left_waiting().await;
    let script = &runtime.script;
    script.then("coordinator", json!([{ "fail": "usage-limit" }]));
    runtime.sessions().recover_queued();
    runtime.turns(3).await;
    runtime.settled().await;
    let inputs = runtime.rows(INPUTS);
    assert!(inputs.contains(r#"["And rates?","queued"]"#), "{inputs}");
    an_hour_goes(&runtime).await;
    runtime.turns(4).await;
    assert!(!runtime.rows(INPUTS).contains("queued"));
}

/// Its session wasn't started again as Althar opened.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_waits_with_no_session_on_its_thread_starts_one_at_the_reset() {
    let runtime = left_waiting().await;
    runtime.settled().await;
    let inputs = runtime.rows(INPUTS);
    assert!(inputs.contains(r#"["And rates?","queued"]"#), "{inputs}");
    an_hour_goes(&runtime).await;
    runtime.turns(3).await;
    assert!(!runtime.rows(INPUTS).contains("queued"));
}

/// Its agent couldn't start just then: the same launch tries it again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_waits_whose_agent_couldnt_start_at_the_reset_goes_a_while_later() {
    let runtime = left_waiting().await;
    runtime.settled().await;
    let beside = &runtime.home.beside;
    let refuses = "CREATE TRIGGER no_session BEFORE INSERT ON provider_sessions BEGIN SELECT RAISE(ABORT, 'no'); END";
    beside.execute_batch(refuses).unwrap();
    an_hour_goes(&runtime).await;
    runtime.settled().await;
    let inputs = runtime.rows(INPUTS);
    assert!(inputs.contains(r#"["And rates?","queued"]"#), "{inputs}");
    beside.execute_batch("DROP TRIGGER no_session").unwrap();
    runtime.home.clock.advance(Duration::from_secs(10)).await;
    runtime.turns(3).await;
    assert!(!runtime.rows(INPUTS).contains("queued"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn its_agents_next_account_goes_on_at_the_effort_picked() {
    let runtime = led().await;
    let accounts = &runtime.now.services.as_ref().unwrap().accounts;
    let work = Add {
        agent_id: "codex".to_owned(),
        name: "Work".to_owned(),
        folder: None,
    };
    accounts.add(work).await.unwrap();
    let instance = runtime.now.launch.instance.clone();
    let rotates = move |writing: &Writing<'_>| {
        let reviser = Reviser {
            instance: &instance,
            actor_id: PERSON,
        };
        let rule = AccountRule {
            rotate: true,
            strategy: None,
            only: None,
        };
        reviser.set_accounts(writing, PROJECT, rule)
    };
    let set: Result<(), ActError> = runtime.home.ledger.write(None, rotates).await;
    set.unwrap();
    let picked = Pick {
        thread_id: COORDINATOR.to_owned(),
        agent_id: None,
        model: None,
        effort: Some("high".to_owned()),
    };
    runtime.sessions().choose_lead(picked).await.unwrap();
    let script = &runtime.script;
    script.then("coordinator", json!([{ "fail": "usage-limit" }]));
    script.then("coordinator", json!([{ "say": "Cents." }]));
    runtime.sends(hello("What are amounts in?")).await;
    runtime.turns(3).await;
    let on = "SELECT agent_id, effort, (SELECT count(DISTINCT account_id) FROM provider_sessions) FROM provider_sessions ORDER BY rowid";
    assert_eq!(
        runtime.rows(on),
        r#"[["codex","high",2],["codex","high",2]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_stopped_as_another_was_to_take_over_starts_nothing_at_the_reset() {
    // While the one that ran out is still there, and once it has gone, its successor not there yet.
    stopped_as_another_takes_over(r#"["claude-code","starting"]"#).await;
    stopped_as_another_takes_over(r#"["codex","superseded"]"#).await;
}

async fn stopped_as_another_takes_over(once: &str) {
    let runtime = led().await;
    let script = &runtime.script;
    script.then("coordinator", json!([{ "fail": "usage-limit" }]));
    runtime.sends(hello("What are amounts in?")).await;
    let taking = || runtime.rows(SESSIONS).contains(once);
    runtime.as_time_goes(until("another starts", taking)).await;
    runtime
        .sessions()
        .stop(COORDINATOR, TurnStopper::Person)
        .await
        .unwrap();
    runtime.settled().await;
    let stopped = runtime.rows(SESSIONS);
    assert!(!stopped.contains("active"), "{stopped}");
    for _ in 0..3 {
        an_hour_goes(&runtime).await;
        runtime.settled().await;
    }
    assert_eq!(runtime.rows(SESSIONS), stopped);
    // What they say next has it, with what they stopped, in a turn after those there were: the stop may have cut the
    // successor's first one short.
    let had = runtime.turns(0).await.len();
    script.then("coordinator", json!([{ "say": "Cents." }]));
    coordinators(&runtime).say(hello("Go on")).await.unwrap();
    let turns = runtime.turns(had + 1).await;
    let inputs = runtime.rows(INPUTS);
    assert!(!inputs.contains("queued"), "{turns:?} {inputs} {stopped}");
}
