//! Try again: what a failed turn said goes again, once, and what the person said in it only at their own word; and a thread
//! whose agent went, or never started, gets one.

use std::sync::Arc;

use althar_kit::background::Latch;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::live::TurnStopper;
use futures_util::future::join;
use serde_json::json;

use crate::common::support::home::THREAD;
use crate::support::{Runtime, asked, message, until};

const INPUTS: &str = "SELECT body, state, held_for_person FROM user_inputs ORDER BY sequence";
const SESSIONS: &str = "SELECT state FROM provider_sessions ORDER BY rowid";

/// A lead whose turn failed on what it was told, its account signed out.
async fn failed() -> Runtime {
    let runtime = Runtime::start().await;
    runtime.script.then("lead", json!([{ "say": "Ready." }]));
    runtime
        .script
        .then("lead", json!([{ "fail": "signed-out" }]));
    runtime.lead().await;
    runtime.turns(1).await;
    runtime.say("Fix it").await;
    runtime.turns(2).await;
    runtime.settled().await;
    runtime
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_turn_goes_again_once_at_the_persons_word() {
    let runtime = failed().await;
    let sessions = runtime.sessions();
    // What it said is theirs, so nothing else tries it again.
    assert!(!sessions.retries_nothing_of_theirs(THREAD).await.unwrap());
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    assert!(sessions.try_again(THREAD, true).await.unwrap());
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "failed:auth_required", "completed"]);
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
    runtime.settled().await;
    // Nothing failed since.
    assert!(!sessions.try_again(THREAD, true).await.unwrap());
    let told = runtime.script.played().prompts.clone();
    let told = told.iter().filter(|prompt| prompt.contains("Fix it"));
    assert_eq!(told.count(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn news_that_failed_goes_again_too() {
    let runtime = Runtime::start().await;
    runtime.script.then("lead", json!([{ "say": "Ready." }]));
    runtime
        .script
        .then("lead", json!([{ "fail": "signed-out" }]));
    runtime.lead().await;
    runtime.turns(1).await;
    let news = Message {
        quiet: true,
        news: true,
        ..Message::of(message(THREAD, "").envelope, THREAD, "The checks failed")
    };
    runtime.sends(news).await;
    runtime.turns(2).await;
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    assert!(runtime.sessions().try_again(THREAD, true).await.unwrap());
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "failed:auth_required", "completed"]);
    let told = runtime.script.played().prompts[2].clone();
    assert!(told.contains("The checks failed"), "{told}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_with_nothing_to_stop_calls_off_no_try_again() {
    let runtime = failed().await;
    let sessions = runtime.sessions();
    let person = Some(TurnStopper::Person);
    sessions.interrupt(THREAD, person, true).await.unwrap();
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    assert!(sessions.try_again(THREAD, true).await.unwrap());
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "failed:auth_required", "completed"]);
}

#[tokio::test]
async fn a_stop_as_a_try_again_begins_leaves_what_failed_as_it_was() {
    let runtime = failed().await;
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    // On one thread: tried again first, and none of its work is done until both have been asked.
    let sessions = runtime.sessions();
    let (tried, stopped) = join(
        sessions.try_again(THREAD, true),
        sessions.stop(THREAD, TurnStopper::Person),
    )
    .await;
    assert!(tried.unwrap_err().is_stopped());
    stopped.unwrap();
    runtime.settled().await;
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
    let runtime = runtime.crash().await;
    runtime.sessions().recover_queued();
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["completed"]]"#);
    // It is still theirs to try again.
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    assert!(runtime.sessions().try_again(THREAD, true).await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_person_said_is_held_where_something_else_tries_again() {
    let runtime = failed().await;
    let sessions = runtime.sessions();
    assert!(sessions.try_again(THREAD, false).await.unwrap());
    runtime.settled().await;
    assert_eq!(runtime.turns(2).await.len(), 2);
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",1]]"#);
    // Their own word lets it go.
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    assert!(sessions.try_again(THREAD, true).await.unwrap());
    assert_eq!(runtime.turns(3).await[2], "completed");
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_whose_agent_was_stopped_gets_it_again() {
    let runtime = Runtime::start().await;
    runtime.script.then("lead", json!([{ "say": "Ready." }]));
    let sessions = runtime.sessions();
    assert!(!sessions.try_again(THREAD, true).await.unwrap());
    runtime.lead().await;
    runtime.turns(1).await;
    runtime.settled().await;
    // It is at rest there: there is nothing to try again.
    assert!(!sessions.try_again(THREAD, true).await.unwrap());
    sessions.stop(THREAD, TurnStopper::Person).await.unwrap();
    assert!(sessions.try_again(THREAD, true).await.unwrap());
    assert_eq!(runtime.rows(SESSIONS), r#"[["completed"],["active"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_that_failed_is_made_again_on_what_it_was_started_on() {
    let runtime = Runtime::start().await;
    let sessions = runtime.sessions();
    let mut starts = asked("codex");
    starts.effort = Some("high".to_owned());
    sessions
        .say_unstarted(&starts, "It is away.".to_owned())
        .await;
    runtime.script.then("lead", json!([{ "say": "Ready." }]));
    assert!(sessions.try_again(THREAD, true).await.unwrap());
    until("its turn", || runtime.script.played().prompts.len() == 1).await;
    let on = "SELECT agent_id, effort FROM provider_sessions";
    assert_eq!(runtime.rows(on), r#"[["codex","high"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_couldn_t_start_is_started_again_at_the_effort_that_was_picked() {
    let runtime = Runtime::start().await;
    let (agents, sessions) = (&runtime.now.agents, runtime.sessions());
    agents.says(|says| says.instead = Some(("/nowhere/agent".to_owned(), Vec::new())));
    let mut starts = asked("codex");
    starts.effort = Some("high".to_owned());
    sessions.start(starts).await.unwrap_err();
    agents.says(|says| says.instead = None);
    runtime.script.then("lead", json!([{ "say": "Ready." }]));
    assert!(sessions.try_again(THREAD, true).await.unwrap());
    until("its turn", || runtime.script.played().prompts.len() == 1).await;
    let on = "SELECT state, effort FROM provider_sessions ORDER BY rowid";
    assert_eq!(runtime.rows(on), r#"[["failed","high"],["active","high"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn words_said_as_a_start_fails_and_as_it_is_made_again_go_once_with_one_brief() {
    let runtime = Runtime::start().await;
    let (agents, sessions) = (&runtime.now.agents, runtime.sessions());
    runtime.say("Before it starts.").await;
    agents.says(|says| says.instead = Some(("/nowhere/agent".to_owned(), Vec::new())));
    sessions.start(asked("codex")).await.unwrap_err();
    runtime.say("Before it starts again.").await;
    let held = Arc::new(Latch::default());
    agents.says(|says| (says.instead, says.held) = (None, Some(held.clone())));
    for _ in 0..3 {
        runtime.script.then("lead", json!([{ "say": "Ready." }]));
    }
    let says = async {
        let starting = "SELECT state FROM provider_sessions WHERE state = 'starting'";
        let begun = || runtime.rows(starting).contains("starting");
        until("it starts again", begun).await;
        runtime.say("As it starts again.").await;
        held.open();
    };
    let (started, ()) = join(sessions.start(asked("codex")), says).await;
    started.unwrap();
    let delivered = || runtime.rows(INPUTS).matches("delivered").count() == 3;
    until("each is delivered", delivered).await;
    runtime.turns(1).await;
    runtime.settled().await;
    let told = runtime.script.played().prompts.join("\n");
    for once in [
        "Before it starts.",
        "Before it starts again.",
        "As it starts again.",
        "Task: Fix the total",
    ] {
        assert_eq!(told.matches(once).count(), 1, "{once} in {told}");
    }
}
