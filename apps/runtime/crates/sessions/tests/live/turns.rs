//! What is said to a thread, given to its agent a turn at a time: sent, queued, said in the turn running, stopped, failed,
//! and never lost nor sent twice.

use althar_agents::connection::Decided;
use althar_rt_sessions::sessions::sending::{Message, Sender};
use althar_rt_sessions::state::prompt::Disposition;
use althar_rt_store::live::TurnStopper;
use serde_json::json;

use crate::common::support::home::THREAD;
use crate::support::{Runtime, asked, message, until};

const INPUTS: &str = "SELECT body, state, held_for_person FROM user_inputs ORDER BY sequence";
const TURNS: &str = "SELECT d.state, d.origin, (SELECT json_group_array(i.body) FROM turn_delivery_inputs di
    JOIN user_inputs i ON i.id = di.user_input_id WHERE di.delivery_id = d.id) FROM turn_deliveries d ORDER BY d.rowid";
const TURNS_ENDED: &str = "SELECT state FROM turn_deliveries ORDER BY rowid";
const SAID: &str = "SELECT kind, coalesce(json_extract(content, '$.text'), json_extract(content, '$.title')) FROM thread_items
    WHERE kind IN ('user_message', 'agent_message', 'notice') ORDER BY sequence";

/// A runtime with the task's lead started, its first turn over.
async fn led() -> Runtime {
    led_by("codex").await
}

async fn led_by(agent_id: &str) -> Runtime {
    let runtime = Runtime::start().await;
    runtime.script.then("lead", json!([{ "say": "Ready." }]));
    runtime.sessions().start(asked(agent_id)).await.unwrap();
    runtime.turns(1).await;
    runtime
}

/// Waits until the agent has begun its scripted turn `count`, which stands open until something ends it.
pub async fn at_work(runtime: &Runtime, count: usize) {
    // The burst the message is in may begin to be waited out only once the clock has moved.
    let given = until("the agent has its turn", || {
        runtime.script.played().given.len() >= count
    });
    runtime.as_time_goes(given).await;
    runtime.settled().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_is_a_turn_and_what_comes_as_it_runs_waits_for_the_next() {
    let runtime = led().await;
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    runtime.script.then("lead", json!([{ "say": "Both." }]));
    runtime.say("Fix it").await;
    at_work(&runtime, 2).await;
    runtime.say("And this").await;
    runtime.say("And that").await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["And this","queued",0],["And that","queued",0]]"#
    );
    runtime
        .sessions()
        .interrupt(THREAD, Some(TurnStopper::Person), true)
        .await
        .unwrap();
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "interrupted", "completed"]);
    assert_eq!(
        runtime.rows(TURNS),
        concat!(
            r#"[["completed","system","[]"],["interrupted","person","[\"Fix it\"]"],"#,
            r#"["completed","person","[\"And this\",\"And that\"]"]]"#,
        )
    );
    // Each is shown where the agent read it.
    assert_eq!(
        runtime.rows(SAID),
        concat!(
            r#"[["agent_message","Ready."],["user_message","Fix it"],["notice","Interrupted by you."],"#,
            r#"["user_message","And this"],["user_message","And that"],["agent_message","Both."]]"#,
        )
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_is_accepted_once_and_can_be_taken_back_while_it_waits() {
    let runtime = led().await;
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    let first = message(THREAD, "Fix it");
    let accepted = runtime.sends(first.clone()).await;
    assert_eq!(runtime.sends(first).await, accepted);
    at_work(&runtime, 2).await;
    runtime.say("Never mind").await;
    let take = async |body: &str| {
        let item = "SELECT id FROM thread_items WHERE json_extract(content, '$.text') = ?1";
        let item: String = runtime
            .home
            .beside
            .query_row(item, [body], |row| row.get(0))
            .unwrap();
        let envelope = message(THREAD, "").envelope;
        runtime.sessions().take_back(envelope, &item).await
    };
    take("Never mind").await.unwrap();
    let late = take("Fix it").await.unwrap_err();
    assert_eq!(late.to_string(), "refused: AlreadyDelivered");
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Never mind","withdrawn",0]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_sent_now_is_said_in_the_turn_running_where_its_agent_takes_it() {
    let runtime = led_by("claude-code").await;
    let working = json!([{ "steered": "takes" }, { "steered": "takes" }]);
    runtime.script.then("lead", working);
    runtime.say("Fix it").await;
    at_work(&runtime, 2).await;
    runtime
        .sends(Message {
            disposition: Disposition::InterruptAndContinue,
            ..message(THREAD, "Use the other one")
        })
        .await;
    until("it is said in the turn", || {
        runtime.script.played().given.len() >= 3
    })
    .await;
    runtime.settled().await;
    assert_eq!(
        runtime.rows(TURNS),
        concat!(
            r#"[["completed","system","[]"],"#,
            r#"["delivered","person","[\"Fix it\",\"Use the other one\"]"]]"#,
        )
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_its_agent_does_not_take_stops_the_turn_and_starts_the_next() {
    let runtime = led_by("claude-code").await;
    let working = json!([{ "steered": "refuses" }, { "steered": "takes" }]);
    runtime.script.then("lead", working);
    runtime
        .script
        .then("lead", json!([{ "say": "The other one." }]));
    runtime.say("Fix it").await;
    at_work(&runtime, 2).await;
    runtime
        .sends(Message {
            disposition: Disposition::InterruptAndContinue,
            ..message(THREAD, "Use the other one")
        })
        .await;
    assert_eq!(
        runtime.turns(3).await,
        ["completed", "interrupted", "completed"]
    );
    assert_eq!(
        runtime.rows(TURNS),
        concat!(
            r#"[["completed","system","[]"],["interrupted","person","[\"Fix it\"]"],"#,
            r#"["completed","person","[\"Use the other one\"]"]]"#,
        )
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_its_agent_does_not_take_is_said_next_though_it_could_not_be_put_back() {
    let runtime = led_by("claude-code").await;
    let refuses = "CREATE TRIGGER refuses BEFORE DELETE ON turn_delivery_inputs
        BEGIN SELECT RAISE(ABORT, 'It is not to be'); END;";
    runtime.home.beside.execute_batch(refuses).unwrap();
    let working = json!([{ "steered": "refuses" }, { "steered": "takes" }]);
    runtime.script.then("lead", working);
    runtime
        .script
        .then("lead", json!([{ "say": "The other one." }]));
    runtime.say("Fix it").await;
    at_work(&runtime, 2).await;
    runtime
        .sends(Message {
            disposition: Disposition::InterruptAndContinue,
            ..message(THREAD, "Use the other one")
        })
        .await;
    assert_eq!(
        runtime.turns(3).await,
        ["completed", "interrupted", "completed"]
    );
    let told = runtime.script.played().prompts.clone();
    assert!(told[2].contains("Use the other one"), "{}", told[2]);
    assert!(!told[2].contains("Fix it"), "{}", told[2]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failure_out_of_reach_holds_the_persons_words_for_their_own() {
    let runtime = led().await;
    runtime.script.then("lead", json!([{ "fail": "service" }]));
    runtime.say("Fix it").await;
    assert_eq!(runtime.turns(2).await, ["completed", "failed:transient"]);
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",1]]"#);
    // A socket's message goes on its own, and lets nothing of theirs go.
    runtime.script.then("lead", json!([{ "say": "Heard." }]));
    runtime
        .sends(Message {
            sender: Sender::Socket,
            ..message(THREAD, "A script's")
        })
        .await;
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","queued",1],["A script's","delivered",0]]"#
    );
    runtime.script.then("lead", json!([{ "say": "Now." }]));
    runtime.say("Go on").await;
    runtime.turns(4).await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["A script's","delivered",0],["Go on","delivered",0]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_signed_out_agent_says_so_and_a_later_message_is_a_turn_again() {
    let runtime = led().await;
    runtime
        .script
        .then("lead", json!([{ "fail": "signed-out" }]));
    runtime.script.then("lead", json!([{ "say": "Back." }]));
    runtime.say("Fix it").await;
    assert_eq!(
        runtime.turns(2).await,
        ["completed", "failed:auth_required"]
    );
    runtime.say("Again").await;
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(SAID),
        concat!(
            r#"[["agent_message","Ready."],["user_message","Fix it"],["notice","Codex is signed out."],"#,
            r#"["user_message","Again"],["agent_message","Back."]]"#,
        )
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_its_agent_dies_in_is_never_sent_again_by_itself() {
    let runtime = led().await;
    runtime.script.then("lead", json!([{ "fail": "gone" }]));
    runtime.say("Fix it").await;
    let turns = runtime.turns(2).await;
    until("its session is lost", || {
        let sessions = runtime.rows("SELECT state FROM provider_sessions");
        sessions.contains("lost")
    })
    .await;
    assert_eq!(turns, ["completed", "failed:agent_exited"]);
    // The turn reads to its end and ends itself, then its session does: what follows is owed once, by the session's.
    let owed = "SELECT kind, count(*) FROM work_items WHERE kind IN ('turn_ended', 'session_ended') GROUP BY kind ORDER BY kind";
    let ends = runtime.rows(owed);
    runtime.script.then("lead", json!([{ "say": "Back." }]));
    let runtime = runtime.restart().await;
    assert_eq!(ends, r#"[["session_ended",1],["turn_ended",1]]"#);
    runtime.sessions().recover_queued();
    runtime.settled().await;
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
    assert_eq!(
        runtime.rows("SELECT count(*) FROM turn_deliveries"),
        "[[2]]"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_says_how_it_stands_in_its_turn_and_after() {
    let runtime = led().await;
    let stands = || runtime.sessions().summary(THREAD).unwrap();
    let rested = stands();
    assert_eq!(rested.turn_started_at, None);
    assert!(rested.turn_ended_at.is_some());
    assert_eq!(rested.background, []);
    let serves = json!([{ "serve": true }, { "steered": "takes" }]);
    runtime.script.then("lead", serves);
    runtime.say("Serve it").await;
    at_work(&runtime, 2).await;
    // Its agent says so as its turn goes on.
    until("a command runs", || !stands().background.is_empty()).await;
    let working = stands();
    assert!(working.turn_started_at > rested.turn_ended_at);
    let left = &working.background[..];
    let [left] = left else {
        panic!("one command left running, not {left:?}");
    };
    assert!(left.command.contains("bun dev"), "{left:?}");
    assert!(!working.stopping && !working.handing_over && !working.held_for_recovery);
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    assert_eq!(runtime.sessions().summary(THREAD), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_stopped_in_its_turn_records_it_first() {
    let runtime = led().await;
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    runtime.say("Fix it").await;
    at_work(&runtime, 2).await;
    runtime.say("Then this").await;
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    assert_eq!(runtime.turns(2).await, ["completed", "interrupted"]);
    // What waited still does, for whoever takes the thread next.
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Then this","queued",0]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_sends_nothing_twice_and_loses_nothing_that_waited() {
    let runtime = led().await;
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    runtime.say("Fix it").await;
    at_work(&runtime, 2).await;
    runtime.say("Then this").await;
    runtime.script.then("lead", json!([{ "say": "This too." }]));
    let runtime = runtime.crash().await;
    assert_eq!(
        runtime.rows(TURNS_ENDED),
        r#"[["completed"],["interruption_uncertain"]]"#
    );
    runtime.sessions().recover_queued();
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(TURNS),
        concat!(
            r#"[["completed","system","[]"],["interruption_uncertain","person","[\"Fix it\"]"],"#,
            r#"["completed","person","[\"Then this\"]"]]"#,
        )
    );
    let given = runtime.script.played().given.clone();
    let words = |said: &str| {
        let has = |one: &&serde_json::Value| one["prompt"].as_str().unwrap().ends_with(said);
        given.iter().filter(has).count()
    };
    assert_eq!((words("Fix it"), words("Then this")), (1, 1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_waits_for_the_persons_answer_and_goes_on_with_it() {
    let runtime = led().await;
    let asks = json!([{ "run": "npm publish" }, { "say": "Got it." }]);
    runtime.script.then("lead", asks);
    runtime.say("Fetch it").await;
    let asked = runtime.waiting().await;
    assert_eq!(
        runtime.rows(TURNS_ENDED),
        r#"[["completed"],["delivered"]]"#
    );
    runtime.answers(&asked, Decided::Allow).await;
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
    let played = runtime.script.played();
    assert_eq!(played.answered[0]["answer"], "allow_once");
    assert!(played.wrong.is_empty(), "{:?}", played.wrong);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_while_a_call_waits_withdraws_it_and_allows_nothing() {
    let runtime = led().await;
    let asks = json!([{ "run": "npm publish", "refused": true }]);
    runtime.script.then("lead", asks);
    runtime.say("Fetch it").await;
    runtime.waiting().await;
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    assert_eq!(runtime.turns(2).await, ["completed", "interrupted"]);
    assert_eq!(
        runtime.rows("SELECT state FROM attention_requests"),
        r#"[["withdrawn"]]"#
    );
    assert_eq!(
        runtime.rows("SELECT state FROM provider_sessions"),
        r#"[["completed"]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_context_compacted_on_request_says_how_far_it_went() {
    let runtime = led().await;
    let envelope = message(THREAD, "").envelope;
    runtime.sessions().compact(envelope, THREAD).await.unwrap();
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
    assert_eq!(
        runtime.rows(SAID),
        concat!(
            r#"[["agent_message","Ready."],["agent_message","Compacted the conversation."],"#,
            r#"["notice","Compacted Codex's context."]]"#,
        )
    );
}
