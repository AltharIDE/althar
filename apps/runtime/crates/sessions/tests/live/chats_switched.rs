//! A chat handed to another agent (packages/runtime/tests/sessions/briefs/carriedOn.test.ts): the new one waits for what is
//! asked next, as the one before did, and goes on at once only with what that left undone, told the thread so far once.

use althar_rt_sessions::sessions::switching::{HandedOn, Switch};
use althar_rt_store::live::TurnStopper;
use serde_json::{Value, json};

use crate::chats::{carries_on, prompts, takes_back, talked};
use crate::common::support::home::THREAD;
use crate::going_wrong::{INPUTS, SESSIONS};
use crate::hand_overs::to;
use crate::support::{Runtime, asked, message, until};
use crate::turns::at_work;

const FIRST: &str = "Which herb goes on the sill?";
const ANSWERED: &str = "Basil likes the sun.";
const MINT: &str = "And the mint?";
const ON_IT: &str = "Carry on with the task from where it stands.";

/// As Althar moves a thread on for a usage limit.
fn moved_on(agent_id: &str) -> Switch {
    Switch {
        by_person: false,
        about: Some(HandedOn::Limit),
        ..to(agent_id)
    }
}

impl Runtime {
    async fn switches(&self, switch: Switch) {
        self.sessions().switch_agent(switch).await.unwrap();
        self.settled().await;
    }

    async fn is_stopped(&self) {
        self.sessions()
            .stop(THREAD, TurnStopper::Person)
            .await
            .unwrap();
        self.settled().await;
    }

    fn plays(&self, turn: Value) {
        self.script.then("lead", turn);
    }

    /// Says `body`, its agent's turn on it the thread's `count`th, which fails so.
    async fn fails(&self, how: &str, body: &str, count: usize) {
        self.plays(json!([{ "fail": how }]));
        self.say(body).await;
        assert_eq!(self.turns(count).await.len(), count);
    }

    /// That nothing went to an agent since its `count`th prompt; then that what is said next carries the chat on.
    async fn waits(&self, count: usize, said_before: &[&str]) {
        assert_eq!(prompts(self).len(), count, "nothing asked, nothing done");
        self.plays(json!([{ "say": "Thyme, then." }]));
        self.say("And the thyme?").await;
        let done = until("it is told", || prompts(self).len() > count);
        self.as_time_goes(done).await;
        self.settled().await;
        assert_eq!(prompts(self).len(), count + 1);
        let said = [said_before, &["And the thyme?"]].concat();
        carries_on(&prompts(self)[count], &said);
    }

    /// That the agent after its `count`th prompt went on by itself, asked for the mint once.
    async fn went_on(&self, count: usize) {
        let done = until("it goes on", || prompts(self).len() > count);
        self.as_time_goes(done).await;
        self.settled().await;
        let told = prompts(self);
        assert_eq!(told.len(), count + 1);
        assert_eq!(told[count].matches(MINT).count(), 1, "{}", told[count]);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_whose_agent_waits_still_waits_however_often_it_is_switched() {
    let runtime = talked().await;
    runtime.is_stopped().await;
    let sessions = runtime.sessions();
    sessions.start(asked("claude-code")).await.unwrap();
    runtime.settled().await;
    runtime.switches(to("codex")).await;
    runtime.switches(to("claude-code")).await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","completed"],["claude-code","superseded"],["codex","superseded"],["claude-code","active"]]"#
    );
    runtime.waits(1, &[FIRST, ANSWERED]).await;
    // Done, neither the person's pick nor Althar's own asks for anything.
    runtime.switches(to("codex")).await;
    runtime.switches(moved_on("claude-code")).await;
    // Nor does one the person sends as the agent that waits is over.
    runtime.is_stopped().await;
    runtime.switches(to("codex")).await;
    assert_eq!(prompts(&runtime).len(), 2, "nothing asked, nothing done");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_said_with_the_switch_goes_at_once() {
    let runtime = talked().await;
    runtime.is_stopped().await;
    let sessions = runtime.sessions();
    sessions.start(asked("claude-code")).await.unwrap();
    runtime.settled().await;
    runtime.plays(json!([{ "say": "Mint prefers shade." }]));
    let switch = Switch {
        message: Some(message(THREAD, MINT)),
        ..to("codex")
    };
    runtime.switches(switch).await;
    runtime.went_on(1).await;
    carries_on(&prompts(&runtime)[1], &[FIRST, ANSWERED, MINT]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_failed_is_asked_once_by_try_again_after_a_switch() {
    let runtime = talked().await;
    runtime.fails("signed-out", MINT, 2).await;
    runtime.is_stopped().await;
    let sessions = runtime.sessions();
    sessions.start(asked("claude-code")).await.unwrap();
    runtime.switches(to("codex")).await;
    assert_eq!(
        prompts(&runtime).len(),
        2,
        "another agent picked asks for nothing"
    );
    runtime.plays(json!([{ "say": "Mint prefers shade." }]));
    assert!(sessions.try_again(THREAD, true).await.unwrap());
    runtime.went_on(2).await;
    carries_on(&prompts(&runtime)[2], &[FIRST, ANSWERED, MINT]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_the_switch_cut_short_goes_on_and_one_the_person_stopped_first_does_not() {
    for stopped in [false, true] {
        let runtime = talked().await;
        runtime.plays(json!([{ "steered": "takes" }]));
        runtime.say(MINT).await;
        at_work(&runtime, 2).await;
        if stopped {
            let sessions = runtime.sessions();
            let by = Some(TurnStopper::Person);
            sessions.interrupt(THREAD, by, true).await.unwrap();
            assert_eq!(runtime.turns(2).await, ["completed", "interrupted"]);
            runtime.switches(to("claude-code")).await;
            runtime.waits(2, &[ANSWERED, MINT]).await;
            continue;
        }
        runtime.plays(json!([{ "say": "Mint prefers shade." }]));
        runtime.switches(to("claude-code")).await;
        runtime.went_on(2).await;
        assert!(prompts(&runtime)[2].ends_with(ON_IT));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_compaction_the_switch_cut_short_leaves_stopped_what_the_person_stopped() {
    let runtime = talked().await;
    runtime.plays(json!([{ "steered": "takes" }]));
    // The compaction, still under way as the switch comes.
    runtime.plays(json!([{ "steered": "takes" }]));
    runtime.say(MINT).await;
    at_work(&runtime, 2).await;
    let sessions = runtime.sessions();
    let by = Some(TurnStopper::Person);
    sessions.interrupt(THREAD, by, true).await.unwrap();
    runtime.turns(2).await;
    let envelope = message(THREAD, "").envelope;
    sessions.compact(envelope, THREAD).await.unwrap();
    at_work(&runtime, 3).await;
    assert_eq!(prompts(&runtime)[2], "/compact");
    runtime.switches(to("claude-code")).await;
    runtime.waits(3, &[ANSWERED, MINT]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_failed_goes_on_with_another_agent_whoever_switched() {
    // Its agent there, the person picks another; its agent gone, Althar moves the chat on.
    for gone in [false, true] {
        let runtime = talked().await;
        runtime.fails("signed-out", MINT, 2).await;
        runtime.plays(json!([{ "say": "Mint prefers shade." }]));
        if gone {
            runtime.is_stopped().await;
            runtime.switches(moved_on("claude-code")).await;
        } else {
            runtime.switches(to("claude-code")).await;
        }
        runtime.went_on(2).await;
    }
    // Gone, the person's own pick is a start: it waits.
    let runtime = talked().await;
    runtime.fails("signed-out", MINT, 2).await;
    runtime.is_stopped().await;
    runtime.switches(to("claude-code")).await;
    runtime.waits(2, &[ANSWERED, MINT]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_request_taken_back_is_nobodys_to_go_on_with() {
    for gone in [false, true] {
        let runtime = talked().await;
        runtime.fails("service", MINT, 2).await;
        if gone {
            runtime.is_stopped().await;
        }
        takes_back(&runtime, MINT).await;
        let switch = if gone { moved_on } else { to };
        runtime.switches(switch("claude-code")).await;
        runtime.waits(2, &[ANSWERED]).await;
        assert!(!prompts(&runtime)[2].contains(MINT));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_an_agent_out_of_usage_was_asked_is_asked_once_of_the_next() {
    let runtime = talked().await;
    runtime.fails("usage-limit", MINT, 2).await;
    runtime.plays(json!([{ "say": "Mint prefers shade." }]));
    runtime.switches(to("claude-code")).await;
    runtime.went_on(2).await;
    assert!(!runtime.rows(INPUTS).contains("queued"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_whose_agent_crashed_waits_with_another_picked() {
    let runtime = talked().await;
    runtime.fails("gone", MINT, 2).await;
    let lost = until("its session is lost", || {
        runtime.rows(SESSIONS) == r#"[["codex","lost"]]"#
    });
    runtime.as_time_goes(lost).await;
    runtime.settled().await;
    runtime.switches(to("claude-code")).await;
    runtime.waits(2, &[ANSWERED, MINT]).await;
}
