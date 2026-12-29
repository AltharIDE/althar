//! A coordinator that rests is let go of, and what is said to it next starts it again (packages/runtime/tests/coordinator/
//! coordinatorIdle.test.ts): its words kept, and given once, however far its end had come as they were said.

use std::process::Command;
use std::time::Duration;

use althar_record::Envelope;
use althar_rt_sessions::sessions::leading::Pick;
use althar_rt_sessions::sessions::sending::Message;
use futures_util::future::join;
use serde_json::json;
use tokio::time::timeout;

use crate::support::{COORDINATOR, Runtime, runs, until};
use crate::{coordinators, hello};

const SESSIONS: &str = "SELECT state FROM provider_sessions ORDER BY rowid";
const INPUTS: &str = "SELECT body, state FROM user_inputs ORDER BY sequence";
const REASONS: &str = "SELECT json_extract(payload, '$.reason') FROM record_events WHERE type = 'provider_session.completed'";
const NOTICES: &str = "SELECT json_extract(content, '$.title'), json_extract(content, '$.description') FROM thread_items WHERE kind = 'notice' ORDER BY rowid";

impl Runtime {
    async fn tells(&self, message: Message) {
        coordinators(self).say(message).await.unwrap();
    }

    /// A while goes by with nothing said.
    async fn rests(&self) {
        for by in [29 * 60, 61, 61] {
            self.goes_by(Duration::from_secs(by)).await;
        }
    }

    async fn is_let_go(&self) {
        let gone = || self.sessions().on(COORDINATOR).is_none();
        self.as_time_goes(until("it is let go of", gone)).await;
        self.settled().await;
    }

    fn pid(&self) -> u32 {
        let running = self.sessions().on(COORDINATOR).unwrap();
        running.process.as_ref().unwrap().pid
    }
}

/// A coordinator whose first turn is over.
async fn led() -> Runtime {
    let runtime = Runtime::with_services().await;
    let said = json!([{ "say": "Amounts are in cents." }]);
    runtime.script.then("coordinator", said);
    runtime.tells(hello("What are amounts in?")).await;
    assert_eq!(runtime.turns(1).await, ["completed"]);
    runtime
}

/// Something Althar tells it, not the person.
fn news(runtime: &Runtime, body: &str) -> Message {
    let envelope = Envelope {
        actor_id: runtime.now.launch.instance.system_id.clone(),
        ..hello(body).envelope
    };
    Message {
        quiet: true,
        news: true,
        ..Message::of(envelope, COORDINATOR, body)
    }
}

fn signal(pid: u32, signal: &str) {
    let pid = pid.to_string();
    let sent = Command::new("kill").args([signal, &pid]).status();
    assert!(sent.unwrap().success());
}

/// One on its way out as it rested, whose agent hasn't gone yet.
async fn closing() -> (Runtime, u32) {
    let runtime = led().await;
    let pid = runtime.pid();
    runtime.goes_by(Duration::from_secs(29 * 60)).await;
    signal(pid, "-STOP");
    let asked = "SELECT count(*) FROM record_events WHERE type = 'provider_session.stop_requested'";
    let stopping = || runtime.rows(asked) == "[[1]]";
    // Looked at twice at most: what ends it can't settle as its agent stands still.
    for _ in 0..2 {
        runtime.home.clock.advance(Duration::from_secs(61)).await;
        let soon = until("it is let go of", stopping);
        if timeout(Duration::from_secs(2), soon).await.is_ok() {
            assert_eq!(runtime.rows(SESSIONS), r#"[["active"]]"#);
            return (runtime, pid);
        }
    }
    panic!("never let go of");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_coordinator_that_rests_is_let_go_of_and_news_starts_it_again() {
    let runtime = led().await;
    let pid = runtime.pid();
    runtime.goes_by(Duration::from_secs(29 * 60)).await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["active"]]"#);
    runtime.rests().await;
    runtime.is_let_go().await;
    assert_eq!(runtime.rows(REASONS), r#"[["idle"]]"#);
    assert!(!runs(pid));
    let said = json!([{ "say": "I see." }]);
    runtime.script.then("coordinator", said);
    runtime
        .tells(news(&runtime, "A task needs attention."))
        .await;
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
    assert_eq!(runtime.rows(SESSIONS), r#"[["completed"],["active"]]"#);
    let told = runtime.script.played().prompts[1].clone();
    assert!(
        told.contains("What are amounts in?") && told.contains("A task needs attention."),
        "{told}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_said_as_it_is_let_go_of_starts_it_again_once() {
    for by_person in [true, false] {
        let (runtime, pid) = closing().await;
        runtime
            .script
            .then("coordinator", json!([{ "say": "Rounded." }]));
        let said = "Round them";
        let said = if by_person {
            hello(said)
        } else {
            news(&runtime, said)
        };
        // Its thread is free only once its agent has gone, which whoever starts it again waits for.
        let goes = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            signal(pid, "-CONT");
        };
        join(runtime.tells(said), goes).await;
        assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
        assert_eq!(
            runtime.rows(INPUTS),
            r#"[["What are amounts in?","delivered"],["Round them","delivered"]]"#
        );
        assert_eq!(runtime.rows(SESSIONS), r#"[["completed"],["active"]]"#);
        assert_eq!(runtime.rows(REASONS), r#"[["idle"]]"#);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_that_cannot_start_again_says_so_once_and_keeps_what_was_said() {
    let (runtime, pid) = closing().await;
    // None starts while an undo is left half done.
    let prepared = format!(
        "INSERT INTO turn_undo_recoveries (command_id, thread_id, plans, state) VALUES ('undo', '{COORDINATOR}', '[]', 'prepared')"
    );
    runtime.home.beside.execute_batch(&prepared).unwrap();
    runtime.sends(hello("Round them")).await;
    signal(pid, "-CONT");
    runtime.is_let_go().await;
    let said = || runtime.rows(NOTICES) != "[]";
    runtime.as_time_goes(until("it is said", said)).await;
    runtime.settled().await;
    let notices = runtime.rows(NOTICES);
    assert_eq!(
        notices.matches("The coordinator couldn’t start.").count(),
        1,
        "{notices}"
    );
    assert!(
        notices.contains("Your earlier message is still queued."),
        "{notices}"
    );
    assert!(runtime.rows(INPUTS).contains(r#"["Round them","queued"]"#));
    let done = "UPDATE turn_undo_recoveries SET state = 'recovered'";
    runtime.home.beside.execute_batch(done).unwrap();
    runtime
        .script
        .then("coordinator", json!([{ "say": "Rounded." }]));
    runtime.tells(hello("Try again")).await;
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
    assert!(!runtime.rows(INPUTS).contains("queued"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_said_as_it_was_let_go_of_is_carried_on_after_a_crash() {
    let (runtime, pid) = closing().await;
    runtime.sends(hello("Round them")).await;
    let runtime = runtime.crash().await;
    assert!(!runs(pid));
    runtime
        .script
        .then("coordinator", json!([{ "say": "Rounded." }]));
    runtime.sessions().recover_queued();
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
    assert!(!runtime.rows(INPUTS).contains("queued"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_at_work_or_with_a_lead_picked_for_its_next_turn_stays() {
    let runtime = led().await;
    let first = runtime.sessions().on(COORDINATOR).unwrap();
    runtime
        .script
        .then("coordinator", json!([{ "steered": "takes" }]));
    runtime.sends(hello("Work")).await;
    let at_work = || {
        runtime.rows("SELECT count(*) FROM turn_deliveries WHERE delivered_at IS NOT NULL")
            == "[[2]]"
    };
    runtime.as_time_goes(until("it is at work", at_work)).await;
    runtime.rests().await;
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["active"]]"#);
    let sessions = runtime.sessions();
    sessions.interrupt(COORDINATOR, None, true).await.unwrap();
    runtime.turns(2).await;
    let other = match first.agent.id.as_str() {
        "codex" => "claude-code",
        _ => "codex",
    };
    // Picked, with nothing said yet: the pick is there however long that takes.
    let picked = Pick {
        thread_id: COORDINATOR.to_owned(),
        agent_id: Some(other.to_owned()),
        model: None,
        effort: None,
    };
    runtime.sessions().choose_lead(picked).await.unwrap();
    runtime.rests().await;
    runtime.settled().await;
    let on = runtime.sessions().on(COORDINATOR).unwrap();
    assert_eq!(on.session_id, first.session_id);
    let next = on.summary().next_lead.unwrap();
    assert_eq!(next.agent_id, other);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_with_a_full_context_compacts_it_before_it_is_let_go_of() {
    let runtime = led().await;
    // With no turn written, the fake says how full its context is.
    runtime.tells(hello("Read it all [context:85]")).await;
    runtime.turns(2).await;
    // Past when it would be let go of, it stays to compact while its cache lasts.
    runtime.rests().await;
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["active"]]"#);
    runtime.rests().await;
    runtime.turns(3).await;
    assert_eq!(runtime.script.played().prompts[2], "/compact");
    runtime.rests().await;
    runtime.is_let_go().await;
    assert_eq!(runtime.rows(REASONS), r#"[["idle"]]"#);
}
