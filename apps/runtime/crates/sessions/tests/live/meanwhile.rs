//! What the person says or stops while something else is under way: an agent that stops, a turn made ready or refused, a
//! crash between their words and an agent's start. What they said after a Stop goes, and what they said before it waits.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::background::Latch;
use althar_rt_sessions::input::batches::INPUT_QUIET;
use althar_rt_sessions::sessions::ports::MayRun;
use althar_rt_sessions::sessions::sending::{Message, Sender};
use althar_rt_store::ActError;
use althar_rt_store::live::TurnStopper;
use futures_util::future::{BoxFuture, FutureExt as _};
use futures_util::poll;
use serde_json::json;

use crate::common::support::home::THREAD;
use crate::going_wrong::{INPUTS, NOTICES, SESSIONS, beginning, led};
use crate::support::{Runtime, message, signal, until};
use crate::turns::at_work;

const TURNS: &str = "SELECT state FROM turn_deliveries ORDER BY rowid";
const YOU: Option<TurnStopper> = Some(TurnStopper::Person);

/// The lead's agent stopped by the person in a turn, its process standing still so the turn can't end yet; `meanwhile` is
/// what is done then, and the runtime is given back once the stop is over.
async fn stopping_as(meanwhile: impl AsyncFnOnce(&Runtime)) -> Runtime {
    stopping(led(&Arc::default()).await, meanwhile).await
}

async fn stopping(runtime: Runtime, meanwhile: impl AsyncFnOnce(&Runtime)) -> Runtime {
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    runtime.say("Fix it").await;
    at_work(&runtime, 2).await;
    stopping_at_work(runtime, meanwhile).await
}

/// As `stopping`, of a lead at work already.
pub async fn stopping_at_work(runtime: Runtime, meanwhile: impl AsyncFnOnce(&Runtime)) -> Runtime {
    let running = runtime.sessions().on(THREAD).unwrap();
    let pid = running.process.as_ref().unwrap().pid;
    signal(pid, "-STOP");
    let mut stop = Box::pin(runtime.sessions().stop(THREAD, TurnStopper::Person));
    assert!(poll!(&mut stop).is_pending());
    meanwhile(&runtime).await;
    assert!(runtime.sessions().on(THREAD).is_some(), "it still stops");
    signal(pid, "-CONT");
    runtime.as_time_goes(stop).await.unwrap();
    runtime
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_said_as_an_agent_stops_starts_another_on_it() {
    let runtime = stopping_as(async |runtime| {
        runtime.script.then("lead", json!([{ "say": "Here." }]));
        runtime
            .sessions()
            .send(message(THREAD, "Go on"))
            .await
            .unwrap();
    })
    .await;
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "interrupted", "completed"]);
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Go on","delivered",0]]"#
    );
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","completed"],["codex","active"]]"#
    );
    assert_eq!(runtime.script.played().prompts.len(), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_after_what_is_said_as_an_agent_stops_starts_none() {
    let runtime = stopping_as(async |runtime| {
        runtime
            .sessions()
            .send(message(THREAD, "Go on"))
            .await
            .unwrap();
        let mut again = Box::pin(runtime.sessions().stop(THREAD, TurnStopper::Person));
        let _ = poll!(&mut again);
    })
    .await;
    runtime.settled().await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Go on","queued",0]]"#
    );
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","completed"]]"#);
    // Nor does the next launch.
    let runtime = runtime.crash().await;
    runtime.sessions().recover_queued();
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","completed"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_asked_twice_is_done_for_both_whichever_comes_first() {
    let stops = Arc::new(Mutex::new(Vec::new()));
    let kept = stops.clone();
    let runtime = stopping_as(async move |runtime| {
        for _ in 0..4 {
            let sessions = runtime.sessions().clone();
            let mut stop = async move { sessions.stop(THREAD, TurnStopper::Person).await }.boxed();
            assert!(poll!(&mut stop).is_pending());
            kept.lock().unwrap().push(stop);
        }
    })
    .await;
    let stops = std::mem::take(&mut *stops.lock().unwrap());
    for stop in stops {
        runtime.as_time_goes(stop).await.unwrap();
    }
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","completed"]]"#);
}

/// The clock stands still, so an agent's time to end its turn never passes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_doesnt_wait_for_a_message_still_being_made_ready() {
    let runtime = Runtime::start().await;
    let sessions = runtime.sessions().clone();
    let preparing = sessions.clone();
    let never = std::future::pending::<()>();
    let mut preparing = async move { preparing.accepting(THREAD, never).await }.boxed();
    assert!(poll!(&mut preparing).is_pending());
    runtime.lead().await;
    // Its first turn reaches its wait for the rest of what they say.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let stop = sessions.stop(THREAD, TurnStopper::Person);
    let stopped = tokio::time::timeout(Duration::from_secs(10), stop).await;
    stopped.expect("it still stops").unwrap();
    assert_eq!(runtime.rows(TURNS), "[]");
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","completed"]]"#);
}

/// Where agents may run: anywhere, but while it holds or refuses.
#[derive(Default)]
struct Place {
    holds: AtomicBool,
    refuses: AtomicBool,
    asked: Latch,
    go: Latch,
}

impl MayRun for Place {
    fn may_run<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<(), ActError>> {
        async {
            if self.holds.load(Ordering::SeqCst) {
                self.asked.open();
                self.go.wait().await;
            }
            match self.refuses.load(Ordering::SeqCst) {
                true => Err(ActError::owed("a part")),
                false => Ok(()),
            }
        }
        .boxed()
    }
}

/// A lead with its first turn over, whose agent runs where `place` says.
async fn led_in(place: &Arc<Place>) -> Runtime {
    let runtime = Runtime::where_it_may(place.clone()).await;
    runtime.script.then("lead", json!([{ "say": "Ready." }]));
    runtime.lead().await;
    runtime.turns(1).await;
    runtime
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_as_another_starts_on_what_was_said_holds_for_the_next_launch() {
    let place = Arc::<Place>::default();
    let runtime = stopping(led_in(&place).await, async |runtime| {
        let said = message(THREAD, "Go on");
        runtime.sessions().send(said).await.unwrap();
        place.holds.store(true, Ordering::SeqCst);
    })
    .await;
    // It has no session yet.
    runtime.as_time_goes(place.asked.wait()).await;
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    place.holds.store(false, Ordering::SeqCst);
    place.go.open();
    runtime.settled().await;
    let runtime = runtime.crash().await;
    runtime.sessions().recover_queued();
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","completed"]]"#);
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Go on","queued",0]]"#
    );
    // It goes with the next one the person starts, and quitting then leaves nothing stopped.
    runtime.script.then("lead", json!([{ "say": "Here." }]));
    runtime.lead().await;
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Go on","delivered",0]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn where_none_can_start_on_what_was_said_the_thread_says_so() {
    let place = Arc::<Place>::default();
    let runtime = stopping(led_in(&place).await, async |runtime| {
        let said = message(THREAD, "Go on");
        runtime.sessions().send(said).await.unwrap();
        place.refuses.store(true, Ordering::SeqCst);
    })
    .await;
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","completed"]]"#);
    assert_eq!(
        runtime.rows(NOTICES),
        r#"[["The waiting message could not resume.","error"]]"#
    );
}

/// The person's answer, as Althar passes it on to their coordinator.
fn answer(body: &str) -> Message {
    Message {
        quiet: true,
        wakes: true,
        ..message(THREAD, body)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_answer_told_as_an_agent_stops_starts_another_on_it() {
    let runtime = stopping_as(async |runtime| {
        runtime.script.then("lead", json!([{ "say": "Here." }]));
        let told = answer("They said yes.");
        runtime.sessions().send(told).await.unwrap();
    })
    .await;
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "interrupted", "completed"]);
    // And where Althar crashed before one had started.
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    runtime.sends(answer("They said no.")).await;
    runtime.settled().await;
    let runtime = runtime.crash().await;
    runtime.script.then("lead", json!([{ "say": "I see." }]));
    runtime.sessions().recover_queued();
    runtime.turns(4).await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["They said yes.","delivered",0],["They said no.","delivered",0]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_note_as_an_agent_stops_starts_none() {
    let runtime = stopping_as(async |runtime| {
        let note = Message {
            quiet: true,
            note: true,
            ..message(THREAD, "By the way")
        };
        runtime.sessions().send(note).await.unwrap();
    })
    .await;
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","completed"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_said_as_an_idle_agent_goes_by_itself_starts_another_on_it() {
    let runtime = led(&Arc::default()).await;
    runtime.script.then("lead", json!([{ "say": "Here." }]));
    // Its burst isn't over as the agent goes.
    let said = message(THREAD, "Go on");
    runtime.sessions().send(said).await.unwrap();
    let running = runtime.sessions().on(THREAD).unwrap();
    signal(running.process.as_ref().unwrap().pid, "-KILL");
    let turns = runtime.turns(2).await;
    assert_eq!(turns, ["completed", "completed"]);
    assert_eq!(runtime.rows(INPUTS), r#"[["Go on","delivered",0]]"#);
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","lost"],["codex","active"]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_waits_as_an_agent_goes_in_its_turn_waits_for_the_persons_way_on() {
    let runtime = led(&Arc::default()).await;
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    runtime.say("Fix it").await;
    at_work(&runtime, 2).await;
    runtime.sends(message(THREAD, "Then this")).await;
    let running = runtime.sessions().on(THREAD).unwrap();
    signal(running.process.as_ref().unwrap().pid, "-KILL");
    let lost = until("it is gone", || {
        runtime.rows(SESSIONS) == r#"[["codex","lost"]]"#
    });
    runtime.as_time_goes(lost).await;
    runtime.settled().await;
    assert!(runtime.sessions().on(THREAD).is_none());
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Then this","queued",0]]"#
    );
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","lost"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_said_after_a_stop_is_carried_on_though_althar_crashed_before_its_agent_started() {
    let runtime = led(&Arc::default()).await;
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    // Kept, and the runtime goes before the start it was said for has written anything.
    runtime.sends(message(THREAD, "Go on")).await;
    runtime.settled().await;
    let runtime = runtime.crash().await;
    assert_eq!(runtime.rows(INPUTS), r#"[["Go on","queued",0]]"#);
    runtime.script.then("lead", json!([{ "say": "Here." }]));
    runtime.sessions().recover_queued();
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
    assert_eq!(runtime.rows(INPUTS), r#"[["Go on","delivered",0]]"#);
    // Once: another launch finds nothing to carry on.
    let runtime = runtime.crash().await;
    runtime.sessions().recover_queued();
    runtime.settled().await;
    assert_eq!(runtime.script.played().prompts.len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_said_before_a_stop_is_not_carried_on() {
    let (runtime, around) = beginning("Fix it").await;
    runtime.sends(message(THREAD, "And this")).await;
    let running = runtime.sessions().on(THREAD).unwrap();
    let mut stop = Box::pin(runtime.sessions().stop(THREAD, TurnStopper::Person));
    assert!(poll!(&mut stop).is_pending());
    until("its agent stops", || running.now().stopping).await;
    around.go.open();
    stop.await.unwrap();
    runtime.settled().await;
    let runtime = runtime.crash().await;
    runtime.sessions().recover_queued();
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","completed"]]"#);
    assert_eq!(runtime.script.played().prompts.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_as_a_turn_is_made_ready_calls_it_off() {
    let runtime = led(&Arc::default()).await;
    let sessions = runtime.sessions();
    // Its burst isn't over, which its turn waits for as it is made ready.
    sessions.send(message(THREAD, "Fix it")).await.unwrap();
    sessions.wake(THREAD);
    runtime.settled().await;
    assert!(sessions.on(THREAD).unwrap().now().lead_held);
    sessions.interrupt(THREAD, YOU, true).await.unwrap();
    runtime.home.clock.advance(INPUT_QUIET).await;
    assert_eq!(runtime.turns(2).await, ["completed", "interrupted"]);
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
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_before_a_turn_holds_nothing_said_after_it() {
    let runtime = led(&Arc::default()).await;
    let sessions = runtime.sessions();
    // Nothing waits: there is nothing to stop.
    sessions.interrupt(THREAD, YOU, true).await.unwrap();
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    runtime.say("Fix it").await;
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
    // Said before the turn that would give both is claimed, it goes with what was stopped.
    sessions.send(message(THREAD, "And this")).await.unwrap();
    sessions.interrupt(THREAD, YOU, true).await.unwrap();
    runtime.script.then("lead", json!([{ "say": "Both." }]));
    runtime.say("Go on").await;
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "completed", "completed"]);
    let last = runtime.script.played().prompts.last().cloned().unwrap();
    assert!(
        last.contains("And this") && last.contains("Go on"),
        "{last}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_said_before_a_stop_waits_with_what_it_called_off() {
    let (runtime, around) = beginning("Fix it").await;
    runtime.sends(message(THREAD, "And this")).await;
    let sessions = runtime.sessions();
    sessions.interrupt(THREAD, YOU, true).await.unwrap();
    around.go.open();
    assert_eq!(runtime.turns(2).await, ["completed", "interrupted"]);
    sessions.wake(THREAD);
    runtime.settled().await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","queued",1],["And this","queued",1]]"#
    );
    assert_eq!(runtime.script.played().prompts.len(), 1);
    // Another launch lets none of it go either.
    let runtime = runtime.restart().await;
    runtime.sessions().recover_queued();
    runtime.settled().await;
    assert_eq!(runtime.script.played().prompts.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_said_after_a_stop_sends_what_it_called_off_too() {
    let (runtime, around) = beginning("Fix it").await;
    let sessions = runtime.sessions();
    sessions.interrupt(THREAD, YOU, true).await.unwrap();
    // Said while the turn it stopped has yet to end.
    runtime.script.then("lead", json!([{ "say": "Both." }]));
    runtime.sends(message(THREAD, "Go on")).await;
    around.go.open();
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "interrupted", "completed"]);
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Go on","delivered",0]]"#
    );
    assert_eq!(runtime.script.played().prompts.len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_turn_the_person_stops_is_not_tried_again() {
    let runtime = led(&Arc::default()).await;
    // Its agent is at another prompt still, which Althar knows nothing of.
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    let running = runtime.sessions().on(THREAD).unwrap();
    let other = running.session.prompt("Something else", &[]).unwrap();
    until("the other prompt is there", || {
        runtime.script.played().prompts.len() == 2
    })
    .await;
    runtime.say("Fix it").await;
    let refused = "SELECT count(*) FROM turn_deliveries WHERE error_class = 'turn_in_progress'";
    let is_refused = || runtime.rows(refused) == "[[1]]";
    until("it is refused", is_refused).await;
    runtime.settled().await;
    runtime
        .sessions()
        .interrupt(THREAD, YOU, true)
        .await
        .unwrap();
    runtime.home.clock.advance(Duration::from_secs(1)).await;
    let turns = runtime.turns(3).await;
    assert_eq!(
        turns,
        ["completed", "failed:turn_in_progress", "interrupted"]
    );
    runtime.home.clock.advance(Duration::from_secs(5)).await;
    runtime.settled().await;
    assert_eq!(runtime.turns(3).await.len(), 3);
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",1]]"#);
    drop(other);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_its_agent_refused_goes_at_the_next_launch_where_this_one_ends_first() {
    let runtime = led(&Arc::default()).await;
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    let running = runtime.sessions().on(THREAD).unwrap();
    let other = running.session.prompt("Something else", &[]).unwrap();
    until("the other prompt is there", || {
        runtime.script.played().prompts.len() == 2
    })
    .await;
    runtime.say("Fix it").await;
    let turns = runtime.turns(2).await;
    assert_eq!(turns, ["completed", "failed:turn_in_progress"]);
    drop((other, running));
    let runtime = runtime.crash().await;
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    runtime.sessions().recover_queued();
    assert_eq!(runtime.turns(3).await[2], "completed");
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_holds_a_sockets_words_too_whatever_launch_comes_after() {
    let runtime = led(&Arc::default()).await;
    let sessions = runtime.sessions();
    let socket = Message {
        sender: Sender::Socket,
        ..message(THREAD, "Fix it")
    };
    sessions.send(socket).await.unwrap();
    sessions.wake(THREAD);
    runtime.settled().await;
    sessions.interrupt(THREAD, YOU, true).await.unwrap();
    runtime.home.clock.advance(INPUT_QUIET).await;
    assert_eq!(runtime.turns(2).await, ["completed", "interrupted"]);
    let runtime = runtime.restart().await;
    runtime.sessions().recover_queued();
    runtime.settled().await;
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",1]]"#);
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","completed"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_whose_end_could_not_be_recorded_ends_as_soon_as_it_can_be() {
    let runtime = led(&Arc::default()).await;
    let beside = &runtime.home.beside;
    let refuses =
        "CREATE TRIGGER refuses BEFORE UPDATE ON turn_deliveries WHEN NEW.state = 'completed'
        BEGIN SELECT RAISE(ABORT, 'It is not to be'); END;";
    beside.execute_batch(refuses).unwrap();
    runtime.script.then("lead", json!([{ "say": "Fixed." }]));
    runtime.say("Fix it").await;
    let said = "SELECT count(*) FROM thread_items WHERE json_extract(content, '$.text') = 'Fixed.'";
    let answered = until("it has answered", || runtime.rows(said) == "[[1]]");
    runtime.as_time_goes(answered).await;
    runtime.settled().await;
    // What is said next waits for it: no turn begins while another reads as running.
    runtime.script.then("lead", json!([{ "say": "Done." }]));
    runtime.say("And this").await;
    runtime.home.clock.advance(Duration::from_secs(5)).await;
    runtime.settled().await;
    assert_eq!(runtime.rows(TURNS), r#"[["completed"],["delivered"]]"#);
    beside.execute_batch("DROP TRIGGER refuses").unwrap();
    let ended = runtime.turns(3).await;
    assert_eq!(ended, ["completed", "completed", "completed"]);
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["And this","delivered",0]]"#
    );
    // What follows from it was owed with its end, once.
    let owed = "SELECT count(*) FROM work_items WHERE kind = 'turn_ended'";
    assert_eq!(runtime.rows(owed), "[[3]]");
    assert_eq!(runtime.script.played().prompts.len(), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_they_interrupted_that_its_agent_never_answered_is_stopped_by_them() {
    let runtime = led(&Arc::default()).await;
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    runtime.say("Fix it").await;
    at_work(&runtime, 2).await;
    let running = runtime.sessions().on(THREAD).unwrap();
    signal(running.process.as_ref().unwrap().pid, "-STOP");
    let sessions = runtime.sessions();
    sessions.interrupt(THREAD, YOU, true).await.unwrap();
    let hurries = async {
        loop {
            runtime.home.clock.advance(Duration::from_millis(250)).await;
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::select! {
        stopped = sessions.stop(THREAD, TurnStopper::Person) => stopped.unwrap(),
        () = hurries => unreachable!("time never ends"),
    }
    let turns = "SELECT state, error_class FROM turn_deliveries ORDER BY rowid";
    let turns = runtime.rows(turns);
    assert_eq!(turns, r#"[["completed",null],["interrupted",null]]"#);
    let said = "SELECT payload FROM record_events WHERE type = 'turn_delivery.interrupted'";
    assert_eq!(runtime.rows(said), r#"[["{\"stoppedBy\":\"person\"}"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_started_to_be_told_something_reads_it_in_its_first_turn() {
    let runtime = Runtime::start().await;
    let sessions = runtime.sessions().clone();
    let starting = async {
        let session = runtime.lead().await;
        // Its turn would go on its brief alone in this time.
        runtime.home.clock.advance(INPUT_QUIET * 10).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(runtime.script.played().prompts.len(), 0);
        let told = message(THREAD, "Carry on with it");
        sessions.send(told).await.unwrap();
        session
    };
    let session = sessions.starting_told(THREAD, starting).await;
    assert_eq!(sessions.on(THREAD).unwrap().session_id, session);
    assert_eq!(runtime.turns(1).await, ["completed"]);
    let prompts = runtime.script.played().prompts.clone();
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    for part in ["Fix the total", "Carry on with it"] {
        assert!(prompts[0].contains(part), "{part} is in {prompts:?}");
    }
}

/// The clock stands still, so a stop that waited out its grace would never be over.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_replaced_as_another_is_started_to_be_told_something_is_not_waited_for() {
    let runtime = led(&Arc::default()).await;
    let sessions = runtime.sessions().clone();
    let starting = async {
        let told = message(THREAD, "Carry on with it");
        sessions.send(told).await.unwrap();
        // The one at rest is woken meanwhile, and waits for all that is said.
        sessions.wake(THREAD);
        tokio::time::sleep(Duration::from_millis(300)).await;
        let stopping = sessions.stop(THREAD, TurnStopper::Connection);
        let stopped = tokio::time::timeout(Duration::from_secs(20), stopping);
        stopped.await.expect("it stops at once").unwrap();
        assert_eq!(runtime.rows(INPUTS), r#"[["Carry on with it","queued",0]]"#);
        runtime.lead().await
    };
    sessions.starting_told(THREAD, starting).await;
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Carry on with it","delivered",0]]"#
    );
}
