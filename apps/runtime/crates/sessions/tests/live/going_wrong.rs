//! What goes wrong around a turn, and never ends in silence nor sends anything twice: an agent that lost its conversation
//! or was turned off, something of Althar's that breaks down or can't be read, and a stop before the prompt went out.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use althar_kit::background::Latch;
use althar_rt_sessions::input::batches::INPUT_QUIET;
use althar_rt_sessions::sessions::ports::{AroundTurns, PersonsTurn, Place, PlaceAsked, Route};
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_sessions::state::prompt::Disposition;
use althar_rt_store::live::TurnStopper;
use futures_util::future::{BoxFuture, FutureExt, ready};
use serde_json::json;

use crate::common::support::home::THREAD;
use crate::support::{COORDINATOR, Runtime, asked, message, until};

pub const INPUTS: &str = "SELECT body, state, held_for_person FROM user_inputs ORDER BY sequence";
pub const NOTICES: &str =
    "SELECT json_extract(content, '$.title'), json_extract(content, '$.severity') FROM thread_items
    WHERE kind = 'notice' ORDER BY sequence";
pub const SESSIONS: &str = "SELECT agent_id, state FROM provider_sessions ORDER BY rowid";

/// What is around the turns of a test's tasks.
#[derive(Default)]
pub struct Around {
    /// How many turns have begun.
    turns: AtomicUsize,
    /// The turn, by its number, that breaks down as it begins.
    breaks: usize,
    /// The turn that waits as it begins, until it is let go.
    waits: usize,
    waiting: Latch,
    pub go: Latch,
    /// How many times a place was asked for.
    asked: AtomicUsize,
    /// There is no place for a turn now.
    full: AtomicBool,
    /// The next time a place is asked for breaks down.
    breaks_asking: AtomicBool,
}

impl AroundTurns for Around {
    fn place(&self, _: PlaceAsked) -> BoxFuture<'_, Option<Place>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        assert!(
            !self.breaks_asking.swap(false, Ordering::SeqCst),
            "The places can't be counted"
        );
        let place: Place = Box::new(());
        ready((!self.full.load(Ordering::SeqCst)).then_some(place)).boxed()
    }

    fn lead_turn<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, ()> {
        let turn = self.turns.fetch_add(1, Ordering::SeqCst) + 1;
        async move {
            assert_ne!(turn, self.breaks, "The folder can't be looked at");
            if turn == self.waits {
                self.waiting.open();
                self.go.wait().await;
            }
        }
        .boxed()
    }

    fn persons_turn(&self, _: PersonsTurn) -> BoxFuture<'_, ()> {
        ready(()).boxed()
    }
}

/// The task's lead, its first turn over.
pub async fn led(around: &Arc<Around>) -> Runtime {
    let runtime = Runtime::around(around.clone()).await;
    runtime.script.then("lead", json!([{ "say": "Ready." }]));
    runtime.lead().await;
    runtime.turns(1).await;
    runtime
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_session_is_started_afresh_and_given_what_waits() {
    let runtime = led(&Arc::default()).await;
    runtime.script.then("lead", json!([{ "fail": "lost" }]));
    runtime
        .script
        .then("lead", json!([{ "say": "Carried on." }]));
    runtime.say("Fix it").await;
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "failed:session_lost", "completed"]);
    assert_eq!(runtime.sessions().handing_over(THREAD), None);
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","superseded"],["codex","active"]]"#
    );
    assert_eq!(
        runtime.rows(NOTICES),
        r#"[["Codex had lost this conversation. Started it afresh.","info"]]"#
    );
    // It is told the task and what was said, whole.
    let told = runtime.script.played().prompts.last().cloned().unwrap();
    for part in ["Fix the total", "Fix it", "where it stands"] {
        assert!(told.contains(part), "{part} is in {told}");
    }
}

/// The task's lead here has no plan under way: tried again by Althar after it went on its own, it takes no turn on its brief.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_gone_on_its_own_is_started_again_and_waits_for_the_person() {
    let runtime = led(&Arc::default()).await;
    runtime.script.then("lead", json!([{ "fail": "gone" }]));
    runtime.say("Fix it").await;
    let turns = runtime.turns(2).await;
    assert_eq!(turns, ["completed", "failed:agent_exited"]);
    runtime.settled().await;
    assert!(runtime.sessions().try_again(THREAD, false).await.unwrap());
    runtime.settled().await;
    assert_eq!(runtime.turns(2).await.len(), 2, "it takes no turn");
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",1]]"#);
    assert!(runtime.sessions().on(THREAD).is_some());
    // Their next words let go what was held for them.
    runtime
        .script
        .then("lead", json!([{ "say": "Carried on." }]));
    runtime.say("Go on").await;
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "failed:agent_exited", "completed"]);
    let told = runtime.script.played().prompts.last().cloned().unwrap();
    for part in ["Fix the total", "Fix it", "Go on"] {
        assert!(told.contains(part), "{part} is in {told}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_lost_in_its_first_turn_is_briefed_again() {
    let runtime = Runtime::start().await;
    runtime
        .script
        .then("coordinator", json!([{ "fail": "lost" }]));
    runtime
        .script
        .then("coordinator", json!([{ "say": "Here." }]));
    let mut first = message(COORDINATOR, "Hello");
    first.envelope.aggregate_id = Some(COORDINATOR.to_owned());
    runtime.sends(first).await;
    let mut starts = asked("codex");
    starts.thread_id = COORDINATOR.to_owned();
    runtime.sessions().start(starts).await.unwrap();
    let turns = runtime.turns(2).await;
    assert_eq!(turns, ["failed:session_lost", "completed"]);
    assert_eq!(runtime.rows(INPUTS), r#"[["Hello","delivered",0]]"#);
    let played = runtime.script.played();
    let told = played.prompts.last().unwrap();
    assert!(told.contains("Carry the conversation on"), "{told}");
    assert!(told.contains("Checkout"), "{told}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_session_that_cannot_start_afresh_stops_and_keeps_what_was_said() {
    let runtime = led(&Arc::default()).await;
    let agents = &runtime.now.agents;
    agents.says(|says| says.instead = Some(("/nowhere/agent".to_owned(), Vec::new())));
    runtime.script.then("lead", json!([{ "fail": "lost" }]));
    runtime.say("Fix it").await;
    let stopped = until("the lost session stops", || {
        runtime.sessions().on(THREAD).is_none()
    });
    runtime.as_time_goes(stopped).await;
    runtime.settled().await;
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",0]]"#);
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","completed"],["codex","failed"]]"#
    );
    let said = runtime.rows(NOTICES);
    let lost = r#"["Codex had lost this conversation.","error"]"#;
    assert!(said.contains(lost), "{said}");
    // Started again, it is given it.
    agents.says(|says| says.instead = None);
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    runtime.lead().await;
    runtime.turns(3).await;
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_as_a_lost_session_is_handed_over_stops_the_thread() {
    let runtime = led(&Arc::default()).await;
    let held = Arc::new(Latch::default());
    let agents = &runtime.now.agents;
    agents.says(|says| says.held = Some(held.clone()));
    runtime.script.then("lead", json!([{ "fail": "lost" }]));
    runtime.say("Fix it").await;
    let starting = until("another session starts", || {
        runtime.rows(SESSIONS).contains("starting")
    });
    runtime.as_time_goes(starting).await;
    // Its thread says who takes it, as the lost one is on its way out.
    let taking = runtime.sessions().handing_over(THREAD).unwrap();
    assert_eq!(taking.agent_id, "codex");
    assert!(runtime.sessions().summary(THREAD).unwrap().handing_over);
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    held.open();
    let stopped = until("the lost session stops", || {
        runtime.sessions().on(THREAD).is_none()
    });
    runtime.as_time_goes(stopped).await;
    runtime.settled().await;
    assert_eq!(runtime.sessions().handing_over(THREAD), None);
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","completed"],["codex","failed"]]"#
    );
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",0]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_turned_off_is_given_nothing_until_it_is_on_again() {
    let runtime = led(&Arc::default()).await;
    let agents = &runtime.now.agents;
    let why = "Codex is turned off. Try again once another agent has room, or hand it to one.";
    agents.says(|says| {
        says.off.push("codex".to_owned());
        let refused = Route::Refused(why.to_owned());
        says.routes.insert("codex".to_owned(), refused);
    });
    runtime.say("Fix it").await;
    let said = until("the thread says so", || runtime.rows(NOTICES).contains(why));
    runtime.as_time_goes(said).await;
    runtime.settled().await;
    runtime.say("And this").await;
    runtime.as_time_goes(tokio::time::sleep(INPUT_QUIET)).await;
    runtime.settled().await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","queued",0],["And this","queued",0]]"#
    );
    // Said once.
    assert_eq!(runtime.rows(NOTICES), format!(r#"[["{why}","warning"]]"#));
    agents.says(|says| {
        says.off.clear();
        says.routes.clear();
    });
    runtime.script.then("lead", json!([{ "say": "Both." }]));
    runtime.sessions().agent_turned("codex");
    runtime.turns(2).await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["And this","delivered",0]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_breaks_down_as_it_begins_ends_and_what_was_said_waits() {
    let around = Arc::new(Around {
        breaks: 2,
        ..Around::default()
    });
    let runtime = led(&around).await;
    runtime.say("Fix it").await;
    let turns = runtime.turns(2).await;
    assert_eq!(turns, ["completed", "failed:unknown"]);
    assert!(!runtime.sessions().on(THREAD).unwrap().in_turn());
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",0]]"#);
    assert_eq!(
        runtime.rows(NOTICES),
        r#"[["Codex couldn't answer.","error"]]"#
    );
    runtime.script.then("lead", json!([{ "say": "Both." }]));
    runtime.say("Go on").await;
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Go on","delivered",0]]"#
    );
}

/// A runtime whose lead's second turn broke down before its prompt went out, as `around` has it.
async fn broken_down(around: &Arc<Around>) -> Runtime {
    let runtime = led(around).await;
    runtime.sends(message(THREAD, "Fix it")).await;
    runtime
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_broken_turn_was_to_give_waits_though_its_deliveries_waited_for_the_words() {
    let around = Arc::new(Around {
        breaks: 2,
        ..Around::default()
    });
    let runtime = led(&around).await;
    let sessions = runtime.sessions();
    // Its deliveries are at the wait for the burst's end already, whose own wake comes after they went on.
    sessions.send(message(THREAD, "Fix it")).await.unwrap();
    sessions.wake(THREAD);
    runtime.settled().await;
    runtime.home.clock.advance(INPUT_QUIET).await;
    assert_eq!(runtime.turns(2).await, ["completed", "failed:unknown"]);
    assert_eq!(around.turns.load(Ordering::SeqCst), 2);
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",0]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_broken_turn_was_to_give_waits_for_the_next_word_whatever_wakes_its_deliveries() {
    let around = Arc::new(Around {
        breaks: 2,
        ..Around::default()
    });
    let runtime = broken_down(&around).await;
    assert_eq!(runtime.turns(2).await, ["completed", "failed:unknown"]);
    for _ in 0..2 {
        runtime.sessions().wake(THREAD);
        runtime.settled().await;
    }
    assert_eq!(around.turns.load(Ordering::SeqCst), 2);
    assert_eq!(runtime.script.played().prompts.len(), 1);
    runtime.script.then("lead", json!([{ "say": "Both." }]));
    runtime.say("Go on").await;
    runtime.turns(3).await;
    let played = runtime.script.played().prompts.clone();
    assert_eq!(played.len(), 2);
    for words in ["Fix it", "Go on"] {
        assert_eq!(played[1].matches(words).count(), 1, "{}", played[1]);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_broken_turn_was_to_give_goes_as_the_person_tries_it_again() {
    let around = Arc::new(Around {
        breaks: 2,
        ..Around::default()
    });
    let runtime = broken_down(&around).await;
    runtime.turns(2).await;
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    runtime.sessions().try_again(THREAD, true).await.unwrap();
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "failed:unknown", "completed"]);
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
    assert_eq!(runtime.script.played().prompts.len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_whose_end_breaks_down_is_over_all_the_same() {
    let runtime = led(&Arc::default()).await;
    let agents = &runtime.now.agents;
    agents.says(|says| says.panics_at_limit = true);
    runtime
        .script
        .then("lead", json!([{ "fail": "usage-limit" }]));
    runtime.say("Fix it").await;
    let turns = runtime.turns(2).await;
    assert_eq!(turns, ["completed", "failed:usage_limit"]);
    // It goes on: its account has usage again, and what waited is given to it.
    agents.says(|says| says.panics_at_limit = false);
    runtime.script.then("lead", json!([{ "say": "Both." }]));
    runtime.say("Go on").await;
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Go on","delivered",0]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_waits_is_tried_again_where_giving_it_breaks_down_or_cannot_be_read() {
    let around: Arc<Around> = Arc::default();
    let runtime = led(&around).await;
    around.breaks_asking.store(true, Ordering::SeqCst);
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    runtime.say("Fix it").await;
    runtime.turns(2).await;
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
    let agents = &runtime.now.agents;
    agents.says(|says| says.unreadable = 2);
    runtime.script.then("lead", json!([{ "say": "Done." }]));
    runtime.say("And this").await;
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "completed", "completed"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_cannot_be_recorded_as_delivered_is_tried_again_and_sent_once() {
    let runtime = led(&Arc::default()).await;
    let beside = &runtime.home.beside;
    let refuses =
        "CREATE TRIGGER refuses BEFORE UPDATE ON turn_deliveries WHEN NEW.state = 'delivered'
        BEGIN SELECT RAISE(ABORT, 'It is not to be'); END;";
    beside.execute_batch(refuses).unwrap();
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    runtime.say("Fix it").await;
    assert_eq!(runtime.turns(2).await, ["completed", "interrupted"]);
    beside.execute_batch("DROP TRIGGER refuses").unwrap();
    runtime.turns(3).await;
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
    // The lead's first turn, and this one, once.
    assert_eq!(runtime.script.played().prompts.len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wait_for_a_place_counts_only_while_there_is_something_to_give() {
    let around: Arc<Around> = Arc::default();
    let runtime = led(&around).await;
    around.full.store(true, Ordering::SeqCst);
    // The place it asks for next is refused.
    let refused = async |body: &str| {
        let before = around.asked.load(Ordering::SeqCst);
        runtime.say(body).await;
        let asks = until("a place is asked for", || {
            around.asked.load(Ordering::SeqCst) > before
        });
        runtime.as_time_goes(asks).await;
        runtime.settled().await;
    };
    refused("Never mind").await;
    let item: String = (runtime.home.beside)
        .query_row(
            "SELECT id FROM thread_items WHERE json_extract(content, '$.text') = 'Never mind'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let envelope = message(THREAD, "").envelope;
    runtime.sessions().take_back(envelope, &item).await.unwrap();
    runtime.sessions().wake(THREAD);
    runtime.settled().await;
    let hour = Duration::from_secs(3_600);
    runtime.home.clock.advance(hour).await;
    refused("Fix it").await;
    runtime.home.clock.advance(Duration::from_secs(5)).await;
    around.full.store(false, Ordering::SeqCst);
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    runtime.sessions().wake(THREAD);
    runtime.turns(2).await;
    let waited = "SELECT json_extract(timings, '$.place') BETWEEN 5000 AND 60000 FROM turn_deliveries ORDER BY rowid DESC LIMIT 1";
    assert_eq!(runtime.rows(waited), "[[1]]");
}

/// A runtime whose second turn waits as it begins, its prompt not out yet.
pub async fn beginning(body: &str) -> (Runtime, Arc<Around>) {
    let around = Arc::new(Around {
        waits: 2,
        ..Around::default()
    });
    let runtime = led(&around).await;
    runtime.say(body).await;
    runtime.as_time_goes(around.waiting.wait()).await;
    (runtime, around)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_stopped_before_its_prompt_goes_out_never_goes() {
    let (runtime, around) = beginning("Fix it").await;
    let stopper = Some(TurnStopper::Person);
    let sessions = runtime.sessions();
    sessions.interrupt(THREAD, stopper, true).await.unwrap();
    around.go.open();
    assert_eq!(runtime.turns(2).await, ["completed", "interrupted"]);
    assert_eq!(runtime.script.played().prompts.len(), 1);
    // It waits for their own word: nothing else sends it.
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",1]]"#);
    assert_eq!(runtime.rows(NOTICES), r#"[["Interrupted by you.","info"]]"#);
    sessions.wake(THREAD);
    runtime.settled().await;
    assert_eq!(runtime.script.played().prompts.len(), 1);
    runtime.script.then("lead", json!([{ "say": "Both." }]));
    runtime.say("Go on").await;
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Go on","delivered",0]]"#
    );
    assert_eq!(runtime.script.played().prompts.len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_sent_now_before_a_prompt_goes_out_goes_with_it_in_one_turn() {
    let (runtime, around) = beginning("Fix it").await;
    runtime.script.then("lead", json!([{ "say": "Both." }]));
    runtime
        .sends(Message {
            disposition: Disposition::InterruptAndContinue,
            ..message(THREAD, "Use the other one")
        })
        .await;
    let stopping = until("the turn is asked to stop", || {
        let running = runtime.home.background.running();
        running.iter().any(|work| work.name == "Sessions.interrupt")
    });
    runtime.as_time_goes(stopping).await;
    around.go.open();
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "interrupted", "completed"]);
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Use the other one","delivered",0]]"#
    );
    assert_eq!(runtime.script.played().prompts.len(), 2);
}
