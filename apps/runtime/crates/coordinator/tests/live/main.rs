//! What is said to a project's coordinator goes to one agent, once, though a launch stops between the person's words and the
//! agent they are for: over the sessions with the scripted fake agent, as their own tests have them. Run where the packages
//! are installed: `cargo test -p althar-rt-coordinator --features althar-rt-coordinator/fake-agent --test live`.
#![cfg(target_os = "linux")]
#![allow(clippy::disallowed_methods, reason = "a test's own server and waits")]

#[path = "../../../sessions/tests/common/mod.rs"]
mod common;
mod out_of_usage;
#[allow(dead_code, reason = "the sessions' tests use the rest")]
#[path = "../../../sessions/tests/live/script.rs"]
mod script;
#[path = "../../../sessions/tests/live/services.rs"]
mod services;
#[allow(dead_code, reason = "the sessions' tests use the rest")]
#[path = "../../../sessions/tests/live/support.rs"]
mod support;

use std::collections::BTreeMap;

use althar_agents::connection::FieldAnswer;
use althar_record::Envelope;
use althar_rt_coordinator::saying::{Coordinator, Parts};
use althar_rt_place::policy::questions::{Answered, QuestionAnswered, Questions, ToTell};
use althar_rt_sessions::sessions::Asked;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::{Live, Reads};
use serde_json::json;

use support::{COORDINATOR, Runtime, asked, message, until};

const INPUTS: &str = "SELECT count(*), state FROM user_inputs GROUP BY state ORDER BY state";
const SESSIONS: &str = "SELECT count(*) FROM provider_sessions";
const EARLIER: &str = "Earlier in this thread, the agent then on it asked the person a question.";

fn hello(body: &str) -> Message {
    let said = message(COORDINATOR, body);
    let envelope = Envelope {
        aggregate_id: Some(COORDINATOR.to_owned()),
        ..said.envelope
    };
    Message { envelope, ..said }
}

/// What follows from the ends of this launch, as the runtime follows them on a coordinator's thread.
fn follow_ups(runtime: &Runtime) -> FollowUps {
    let home = &runtime.home;
    FollowUps::followed(
        home.ledger.clone(),
        home.background.clone(),
        home.scope.child(),
        runtime.now.launch.id.clone(),
        |_, _| &["Situations.answered"],
    )
}

/// The coordinators of this launch.
fn coordinators(runtime: &Runtime) -> Coordinator {
    Coordinator::new(Parts {
        sessions: runtime.sessions().clone(),
        limits: runtime.now.services.as_ref().unwrap().limits.clone(),
        reads: Reads::new(runtime.home.ledger.store().clone()),
        instance: runtime.now.launch.instance.clone(),
    })
}

/// What an earlier launch owed is given, as one starts.
async fn resumes(runtime: &Runtime) {
    let follow_ups = follow_ups(runtime);
    coordinators(runtime).follow(&follow_ups, &runtime.home.scope);
    follow_ups.resume().await;
    runtime.settled().await;
}

/// The person's answer to a question whose coordinator was stopped, kept, with what is still to tell.
async fn answered(runtime: &Runtime) -> (Questions, Box<ToTell>) {
    runtime.sends(hello("Hello")).await;
    let asking = Asked {
        thread_id: COORDINATOR.to_owned(),
        ..asked("codex")
    };
    runtime.sessions().start(asking).await.unwrap();
    runtime.turns(1).await;
    // Said by itself, the fake plays the scenario it names.
    runtime.sends(hello("question")).await;
    let attention_id = runtime.waiting().await;
    let stop = runtime.sessions().stop(COORDINATOR);
    runtime.as_time_goes(stop).await.unwrap();
    runtime.settled().await;
    let home = &runtime.home;
    let questions = Questions::new(
        home.ledger.clone(),
        runtime.now.launch.instance.clone(),
        Live::new(),
        follow_ups(runtime),
        home.background.clone(),
        home.scope.child(),
    );
    let sqlite = FieldAnswer {
        values: vec!["sqlite".to_owned()],
        ..FieldAnswer::default()
    };
    let given = QuestionAnswered {
        envelope: Envelope {
            command_type: "question.answer",
            aggregate_id: Some(attention_id.clone()),
            ..message(COORDINATOR, "").envelope
        },
        sender: None,
        attention_id,
        answers: BTreeMap::from([("database".to_owned(), sqlite)]),
        keep: false,
    };
    let Answered::ToTell(tell) = questions.answer(given).await.unwrap() else {
        panic!("the agent that asked has gone");
    };
    (questions, tell)
}

/// How many prompts the agents were given with a question's answer.
fn told(runtime: &Runtime) -> usize {
    let prompts = &runtime.script.played().prompts;
    prompts.iter().filter(|one| one.contains(EARLIER)).count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_answer_told_to_nobody_before_a_crash_is_told_by_the_next_launch_once() {
    let runtime = Runtime::with_services().await;
    // The answer is kept, and the runtime goes before anyone is told of it.
    let kept = answered(&runtime).await;
    let runtime = runtime.crash().await;
    drop(kept);
    assert_eq!(told(&runtime), 0);
    resumes(&runtime).await;
    let telling = until("it is told", || told(&runtime) == 1);
    runtime.as_time_goes(telling).await;
    runtime.settled().await;
    assert_eq!(runtime.rows(INPUTS), r#"[[3,"delivered"]]"#);
    // The next launch owes it nobody.
    let runtime = runtime.crash().await;
    resumes(&runtime).await;
    assert_eq!(told(&runtime), 1);
    assert_eq!(runtime.rows(INPUTS), r#"[[3,"delivered"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_answer_that_was_told_is_told_no_more() {
    let runtime = Runtime::with_services().await;
    let (questions, tell) = answered(&runtime).await;
    let attention_id = "SELECT id FROM attention_requests";
    let attention_id: String = (runtime.home.beside)
        .query_row(attention_id, [], |row| row.get(0))
        .unwrap();
    let coordinators = coordinators(&runtime);
    let telling = coordinators.tell_answer(&attention_id, &tell.thread_id, &tell.body);
    telling.await.unwrap();
    // Told, and the runtime goes before it could say so: told again, it is the same message.
    let runtime = runtime.crash().await;
    resumes(&runtime).await;
    assert_eq!(runtime.rows("SELECT count(*) FROM user_inputs"), "[[3]]");
    questions.has_told(*tell);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_said_to_a_coordinator_no_agent_had_started_on_is_carried_on() {
    let runtime = Runtime::with_services().await;
    // Kept, and the runtime goes before the coordinator's session is recorded.
    runtime.sends(hello("What are amounts in?")).await;
    let runtime = runtime.crash().await;
    assert_eq!(runtime.rows(SESSIONS), "[[0]]");
    runtime
        .script
        .then("coordinator", json!([{ "say": "Cents." }]));
    let home = &runtime.home;
    coordinators(&runtime).carry_on(&home.background, &home.scope);
    assert_eq!(runtime.turns(1).await, ["completed"]);
    assert_eq!(runtime.rows(INPUTS), r#"[[1,"delivered"]]"#);
    // One that has had a session is the sessions' to carry on.
    let runtime = runtime.crash().await;
    let home = &runtime.home;
    coordinators(&runtime).carry_on(&home.background, &home.scope);
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), "[[1]]");
}
