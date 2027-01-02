//! Threads handed from one agent to another, or to a fresh session: as the person switches, picks a lead or turns an agent
//! off, and as a folder moves or a lead takes its thread back. What was said is given once, and to the one that leads then.

use althar_rt_store::live::TurnStopper;
use std::sync::Arc;

use althar_kit::background::Latch;
use althar_rt_sessions::input::batches::INPUT_QUIET;
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_sessions::sessions::leading::{Leads, Pick};
use althar_rt_sessions::sessions::ports::{Onward, Route};
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_sessions::sessions::switching::{HandedOn, Switch};
use althar_rt_sessions::turns::thread_moves::HeldForMove;
use futures_util::poll;
use serde_json::json;

use crate::common::support::home::THREAD;
use crate::going_wrong::{INPUTS, NOTICES, SESSIONS, led};
use crate::support::{Runtime, asked, message, until};
use crate::turns::at_work;

const RUNS_ON: &str = "SELECT agent_id, state, model, effort FROM provider_sessions ORDER BY rowid";
const CHOICES: &str =
    "SELECT json_extract(payload, '$.nextLead.agentId'), json_extract(payload, '$.nextLead.model'),
      json_extract(payload, '$.choice.agentId'), json_extract(payload, '$.resolved')
    FROM record_events WHERE type = 'provider_session.lead_choice_changed' ORDER BY sequence";

pub fn to(agent_id: &str) -> Switch {
    Switch {
        asked: asked(agent_id),
        by_person: true,
        ..Switch::default()
    }
}

fn pick(agent_id: Option<&str>, model: Option<&str>) -> Pick {
    Pick {
        thread_id: THREAD.to_owned(),
        agent_id: agent_id.map(str::to_owned),
        model: model.map(str::to_owned),
        effort: None,
    }
}

/// Where the work of an agent turned off goes: Claude Code.
fn onward() -> Route {
    Route::Onward {
        to: Onward {
            agent_id: "claude-code".to_owned(),
            account_id: None,
            model: None,
            off: true,
        },
        said: "Codex is turned off, so Claude Code takes the work over.".to_owned(),
    }
}

impl Runtime {
    async fn picks(&self, picked: Pick) -> Leads {
        self.sessions().choose_lead(picked).await.unwrap()
    }

    /// Has each start wait before its agent's process is, until the latch is open.
    fn holds_starts(&self) -> Arc<Latch> {
        let held = Arc::new(Latch::default());
        self.now.agents.says(|says| says.held = Some(held.clone()));
        held
    }

    /// Whether another agent takes the thread now.
    async fn is_handing_over(&self) {
        until("another takes the thread", || {
            self.sessions().handing_over(THREAD).is_some()
        })
        .await;
    }

    fn asked_with(&self, prompt: usize, words: &str) -> usize {
        self.script.played().prompts[prompt].matches(words).count()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_switch_gives_the_thread_to_the_new_agent_with_what_was_said_and_what_was_held() {
    let runtime = led(&Arc::default()).await;
    runtime.script.then("lead", json!([{ "fail": "service" }]));
    runtime.say("Fix it").await;
    assert_eq!(runtime.turns(2).await, ["completed", "failed:transient"]);
    runtime.script.then("lead", json!([{ "say": "Mine now." }]));
    let switch = Switch {
        message: Some(message(THREAD, "Take it from here")),
        ..to("claude-code")
    };
    let session = runtime.sessions().switch_agent(switch).await.unwrap();
    assert_eq!(runtime.sessions().on(THREAD).unwrap().session_id, session);
    runtime.home.clock.advance(INPUT_QUIET).await;
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","superseded"],["claude-code","active"]]"#
    );
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Take it from here","delivered",0]]"#
    );
    assert!(
        runtime
            .rows(NOTICES)
            .contains("Switched from Codex to Claude Code.")
    );
    // One turn: the brief of a thread taken over, then the person's words, each once.
    assert_eq!(runtime.script.played().prompts.len(), 3);
    assert_eq!(runtime.asked_with(2, "Take it from here"), 1);
    assert!(runtime.asked_with(2, "Codex") > 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_given_replaces_the_one_picked_and_takes_the_thread_with_the_next_message() {
    let runtime = led(&Arc::default()).await;
    let sessions = runtime.sessions().clone();
    let lead = |agent_id: &str, model: Option<&str>| LeadChoice {
        agent_id: agent_id.to_owned(),
        model: model.map(str::to_owned),
        effort: None,
    };
    let given = sessions.lead_by("thr_elsewhere", lead("codex", None)).await;
    assert_eq!(given.unwrap(), None, "no session is on it");
    runtime
        .picks(pick(Some("claude-code"), Some("small")))
        .await;
    let given = sessions.lead_by(THREAD, lead("codex", None)).await;
    assert_eq!(given.unwrap(), Some(Leads::Now), "it leads already");
    let given = sessions
        .lead_by(THREAD, lead("claude-code", Some("large")))
        .await;
    assert_eq!(given.unwrap(), Some(Leads::Next));
    assert_eq!(
        runtime.rows(CHOICES),
        r#"[["claude-code","small","claude-code",null],[null,null,"codex",null],["claude-code","large","claude-code",null]]"#
    );
    runtime.script.then("lead", json!([{ "say": "Mine now." }]));
    runtime.say("Fix it").await;
    runtime.turns(2).await;
    let on: Vec<Vec<serde_json::Value>> = serde_json::from_str(&runtime.rows(RUNS_ON)).unwrap();
    let on: Vec<_> = on.iter().map(|row| &row[..3]).collect();
    assert_eq!(on.len(), 2, "{on:?}");
    assert_eq!(
        on[1],
        [json!("claude-code"), json!("active"), json!("large")]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_switch_that_fails_leaves_the_lead_working_with_what_was_picked_of_it() {
    let runtime = led(&Arc::default()).await;
    let held = runtime.holds_starts();
    let nowhere = ("/nowhere/agent".to_owned(), Vec::new());
    runtime.now.agents.says(|says| says.instead = Some(nowhere));
    let sessions = runtime.sessions().clone();
    let switching = sessions.switch_agent(to("claude-code"));
    let meanwhile = async {
        runtime.is_handing_over().await;
        // Picked of the one that never starts, it goes with it; of the one that carries on, it is set on it.
        runtime.picks(pick(None, Some("large"))).await;
        let to = runtime.sessions().handing_over(THREAD).unwrap();
        assert_eq!(
            (to.agent_id.as_str(), to.model.as_deref()),
            ("claude-code", Some("large"))
        );
        runtime.say("Fix it").await;
        assert_eq!(
            runtime.picks(pick(Some("codex"), Some("large"))).await,
            Leads::Next
        );
        held.open();
    };
    let (switched, ()) = futures_util::join!(switching, meanwhile);
    assert!(switched.is_err());
    runtime.script.then("lead", json!([{ "say": "Still me." }]));
    runtime.turns(2).await;
    assert_eq!(
        runtime.rows(RUNS_ON),
        r#"[["codex","active","large","medium"],["claude-code","failed",null,null]]"#
    );
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
    assert!(runtime.sessions().handing_over(THREAD).is_none());
    assert_eq!(runtime.sessions().summary(THREAD).unwrap().next_lead, None);
}

/// Its answer gives the words back to who said them: waiting in the thread too, they would go twice.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_said_with_a_switch_that_fails_waits_nowhere_and_goes_once_as_it_is_said_again() {
    let runtime = led(&Arc::default()).await;
    let refuses = "CREATE TRIGGER refuses BEFORE UPDATE OF state ON provider_sessions
        WHEN NEW.state = 'active' AND NEW.agent_id = 'claude-code' BEGIN SELECT RAISE(ABORT, 'It is not to be'); END";
    runtime.home.beside.execute_batch(refuses).unwrap();
    let with_words = || Switch {
        message: Some(message(THREAD, "Take it from here")),
        ..to("claude-code")
    };
    let switched = runtime.sessions().switch_agent(with_words()).await;
    assert!(switched.is_err());
    runtime.settled().await;
    let withdrawn = r#"["Take it from here","withdrawn",0]"#;
    assert_eq!(runtime.rows(INPUTS), format!("[{withdrawn}]"));
    let allows = "DROP TRIGGER refuses";
    runtime.home.beside.execute_batch(allows).unwrap();
    runtime.script.then("lead", json!([{ "say": "Mine now." }]));
    let switched = runtime.sessions().switch_agent(with_words()).await;
    switched.unwrap();
    runtime.home.clock.advance(INPUT_QUIET).await;
    runtime.turns(2).await;
    let delivered = r#"["Take it from here","delivered",0]"#;
    assert_eq!(runtime.rows(INPUTS), format!("[{withdrawn},{delivered}]"));
    assert_eq!(runtime.asked_with(1, "Take it from here"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_as_another_takes_over_stops_both() {
    let runtime = led(&Arc::default()).await;
    let held = runtime.holds_starts();
    let sessions = runtime.sessions().clone();
    let switching = sessions.switch_agent(to("claude-code"));
    let stopping = async {
        runtime.is_handing_over().await;
        runtime
            .sessions()
            .stop(THREAD, TurnStopper::Person)
            .await
            .unwrap();
        held.open();
    };
    let (switched, ()) = futures_util::join!(switching, stopping);
    assert!(switched.unwrap_err().is_stopped());
    runtime.settled().await;
    assert!(runtime.sessions().on(THREAD).is_none());
    let sessions = runtime.rows(SESSIONS);
    assert!(
        sessions.starts_with(r#"[["codex","completed"],["claude-code","#),
        "{sessions}"
    );
    assert!(!sessions.contains("active"), "{sessions}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_lead_picked_takes_the_thread_with_what_is_said_next() {
    let runtime = led(&Arc::default()).await;
    assert_eq!(
        runtime.picks(pick(Some("claude-code"), None)).await,
        Leads::Next
    );
    runtime.settled().await;
    // Nothing said yet: the one on the thread has it still, and picked back it keeps it.
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","active"]]"#);
    assert_eq!(runtime.picks(pick(Some("codex"), None)).await, Leads::Now);
    assert_eq!(runtime.sessions().summary(THREAD).unwrap().next_lead, None);
    runtime
        .picks(pick(Some("claude-code"), Some("large")))
        .await;
    runtime.script.then("lead", json!([{ "say": "Mine now." }]));
    runtime.say("Fix it").await;
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
    assert_eq!(
        runtime.rows(RUNS_ON),
        r#"[["codex","superseded","small","medium"],["claude-code","active","large","medium"]]"#
    );
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
    assert_eq!(runtime.asked_with(1, "Fix it"), 1);
    assert_eq!(
        runtime.rows(CHOICES),
        concat!(
            r#"[["claude-code",null,"claude-code",null],[null,null,"codex",null],"#,
            r#"["claude-code","large","claude-code",null],[null,null,null,null]]"#
        )
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_picked_is_set_between_turns_and_the_thread_says_so() {
    let runtime = led(&Arc::default()).await;
    assert_eq!(runtime.picks(pick(None, Some("small"))).await, Leads::Now);
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    runtime.say("Fix it").await;
    at_work(&runtime, 2).await;
    runtime.picks(pick(None, Some("large"))).await;
    // It works still: what it is on is what it was.
    assert_eq!(
        runtime.rows(RUNS_ON),
        r#"[["codex","active","small","medium"]]"#
    );
    let interrupted = runtime.sessions().interrupt(THREAD, None, true);
    interrupted.await.unwrap();
    runtime.turns(2).await;
    assert_eq!(
        runtime.rows(RUNS_ON),
        r#"[["codex","active","large","medium"]]"#
    );
    assert!(runtime.rows(NOTICES).contains("Model changed to Large."));
    let harder = Pick {
        effort: Some("high".to_owned()),
        ..pick(None, None)
    };
    runtime.picks(harder).await;
    runtime.settled().await;
    assert_eq!(
        runtime.rows(RUNS_ON),
        r#"[["codex","active","large","high"]]"#
    );
    assert!(runtime.rows(NOTICES).contains("Effort changed to high."));
    runtime.picks(pick(None, Some("nowhere"))).await;
    runtime.settled().await;
    let notices = runtime.rows(NOTICES);
    assert!(
        notices.contains("Codex stays on its model as it is: "),
        "{notices}"
    );
    assert_eq!(runtime.sessions().summary(THREAD).unwrap().next_lead, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_picked_as_another_starts_leads_from_its_first_turn() {
    let runtime = led(&Arc::default()).await;
    let held = runtime.holds_starts();
    let sessions = runtime.sessions().clone();
    let switching = sessions.switch_agent(to("claude-code"));
    let picking = async {
        runtime.is_handing_over().await;
        assert_eq!(runtime.picks(pick(None, Some("large"))).await, Leads::Next);
        // Shown on the one going out, while it holds the thread.
        let next = runtime
            .sessions()
            .summary(THREAD)
            .unwrap()
            .next_lead
            .unwrap();
        assert_eq!(
            (next.agent_id.as_str(), next.model.as_deref()),
            ("claude-code", Some("large"))
        );
        held.open();
    };
    let (switched, ()) = futures_util::join!(switching, picking);
    switched.unwrap();
    runtime.script.then("lead", json!([{ "say": "Large." }]));
    runtime.turns(2).await;
    let set = "SELECT (SELECT min(sequence) FROM record_events WHERE type = 'provider_session.model_changed')
        < (SELECT max(sequence) FROM record_events WHERE type = 'turn_delivery.delivered')";
    assert_eq!(runtime.rows(set), "[[1]]");
    assert_eq!(
        runtime.rows(RUNS_ON),
        r#"[["codex","superseded","small","medium"],["claude-code","active","large","medium"]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_agent_going_out_picked_back_takes_the_thread_again() {
    let runtime = led(&Arc::default()).await;
    let held = runtime.holds_starts();
    let sessions = runtime.sessions().clone();
    let switching = sessions.switch_agent(to("claude-code"));
    let picking = async {
        runtime.is_handing_over().await;
        runtime.picks(pick(Some("codex"), None)).await;
        held.open();
    };
    let (switched, ()) = futures_util::join!(switching, picking);
    switched.unwrap();
    runtime.turns(2).await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","superseded"],["claude-code","superseded"],["codex","active"]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_turned_off_hands_its_thread_on_from_its_next_turn() {
    let runtime = led(&Arc::default()).await;
    runtime.now.agents.says(|says| {
        says.off.push("codex".to_owned());
        says.routes.insert("codex".to_owned(), onward());
    });
    runtime.sessions().leave_agent("codex").await;
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","active"]]"#);
    assert!(
        runtime
            .rows(NOTICES)
            .contains("so Claude Code takes the work over.")
    );
    runtime.say("Fix it").await;
    runtime.turns(2).await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","superseded"],["claude-code","active"]]"#
    );
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_whose_folder_moved_starts_afresh_there() {
    let runtime = led(&Arc::default()).await;
    let sessions = runtime.sessions();
    assert_eq!(sessions.hold_for_move(THREAD), HeldForMove::Held);
    runtime.say("Fix it").await;
    runtime.settled().await;
    // Held as it moves, it takes nothing.
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",0]]"#);
    sessions.moved(THREAD, None);
    let nowhere = ("/nowhere/agent".to_owned(), Vec::new());
    runtime.now.agents.says(|says| says.instead = Some(nowhere));
    sessions.move_done(THREAD);
    // The burst the message is in may only now be waited out.
    let tried = until("it is tried there", || {
        runtime.rows(SESSIONS).contains("failed")
    });
    runtime.as_time_goes(tried).await;
    runtime.settled().await;
    // It couldn't start: what was said waits for the next try there.
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","active"],["codex","failed"]]"#
    );
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",0]]"#);
    runtime.now.agents.says(|says| says.instead = None);
    runtime.say("And this").await;
    runtime.turns(2).await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","superseded"],["codex","failed"],["codex","active"]]"#
    );
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["And this","delivered",0]]"#
    );
    assert!(
        runtime
            .rows(NOTICES)
            .contains("Started Codex afresh in its new folder.")
    );
}

/// Claude Code standing in for Codex, which is out of usage, once its first turn is over, with its session's id.
async fn stood_in_for() -> (Runtime, String) {
    let runtime = led(&Arc::default()).await;
    let until_then = "2026-11-02T12:00:00.000Z".to_owned();
    (runtime.now.agents).says(|says| says.out.insert("codex".to_owned(), until_then));
    let switch = Switch {
        said: Some("Codex is out of usage. Claude Code takes over.".to_owned()),
        about: Some(HandedOn::Limit),
        by_person: false,
        ..to("claude-code")
    };
    let stand_in = runtime.sessions().switch_agent(switch).await.unwrap();
    runtime.turns(2).await;
    (runtime, stand_in)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_out_of_usage_is_stood_in_for_and_takes_its_thread_back() {
    let (runtime, stand_in) = stood_in_for().await;
    let kept = "SELECT json_extract(payload, '$.standsIn.agentId'), json_extract(payload, '$.standsIn.until')
        FROM record_events WHERE type = 'provider_session.starting' ORDER BY sequence DESC LIMIT 1";
    assert_eq!(
        runtime.rows(kept),
        r#"[["codex","2026-11-02T12:00:00.000Z"]]"#
    );
    runtime.now.agents.says(|says| says.out.clear());
    assert!(
        runtime
            .sessions()
            .give_back(THREAD, &stand_in)
            .await
            .unwrap()
    );
    // A choice of the person's since stands: nothing is given back over it.
    assert!(
        !runtime
            .sessions()
            .give_back(THREAD, &stand_in)
            .await
            .unwrap()
    );
    runtime.say("Fix it").await;
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","superseded"],["claude-code","superseded"],["codex","active"]]"#
    );
    assert!(runtime.rows(NOTICES).contains("codex leads again."));
    assert_eq!(runtime.rows(kept), "[[null,null]]");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_waits_for_usage_goes_with_another_agent_picked() {
    let runtime = led(&Arc::default()).await;
    let until_then = "2026-11-02T12:00:00.000Z".to_owned();
    (runtime.now.agents).says(|says| says.out.insert("codex".to_owned(), until_then));
    runtime.say("Fix it").await;
    let sessions = runtime.sessions().clone();
    let mut picking = Box::pin(sessions.choose_lead(pick(Some("claude-code"), None)));
    let _ = poll!(&mut picking);
    picking.await.unwrap();
    runtime.turns(2).await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","superseded"],["claude-code","active"]]"#
    );
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","delivered",0]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_back_in_usage_leads_again_where_the_one_standing_in_was_stopped() {
    // Whether it was queued to take its thread back before the stop, or not.
    for queued in [false, true] {
        let (runtime, stand_in) = stood_in_for().await;
        let sessions = runtime.sessions();
        if queued {
            runtime.now.agents.says(|says| says.out.clear());
            assert!(sessions.give_back(THREAD, &stand_in).await.unwrap());
        }
        sessions.stop(THREAD, TurnStopper::Person).await.unwrap();
        runtime.now.agents.says(|says| says.out.clear());
        assert!(sessions.start_last(THREAD).await.unwrap());
        assert_eq!(
            runtime.rows(SESSIONS),
            r#"[["codex","superseded"],["claude-code","completed"],["codex","active"]]"#
        );
        assert!(runtime.rows(NOTICES).contains("codex leads again."));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_standing_in_carries_on_where_the_lead_back_in_usage_cannot_start() {
    let (runtime, stand_in) = stood_in_for().await;
    let sessions = runtime.sessions();
    let nowhere = ("/nowhere/agent".to_owned(), Vec::new());
    runtime.now.agents.says(|says| {
        says.out.clear();
        says.instead = Some(nowhere);
    });
    assert!(sessions.give_back(THREAD, &stand_in).await.unwrap());
    runtime.say("Fix it").await;
    runtime.turns(3).await;
    let on = "SELECT s.agent_id FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
        ORDER BY d.rowid DESC LIMIT 1";
    assert_eq!(runtime.rows(on), r#"[["claude-code"]]"#);
    assert!(
        runtime
            .rows(NOTICES)
            .contains("Claude Code carries on: the agent it was changed to couldn’t start.")
    );
    // It stands in still: the next turn is the lead's, which starts now.
    runtime.now.agents.says(|says| says.instead = None);
    assert!(sessions.give_back(THREAD, &stand_in).await.unwrap());
    runtime.say("And this").await;
    runtime.turns(4).await;
    assert_eq!(runtime.rows(on), r#"[["codex"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_is_never_given_back_over_what_the_person_picked_of_the_one_standing_in() {
    let (runtime, stand_in) = stood_in_for().await;
    let sessions = runtime.sessions();
    runtime.now.agents.says(|says| says.out.clear());
    let picked = pick(Some("claude-code"), Some("large"));
    let _ = tokio::join!(sessions.give_back(THREAD, &stand_in), runtime.picks(picked));
    runtime.settled().await;
    assert!(!sessions.give_back(THREAD, &stand_in).await.unwrap());
    runtime.say("Fix it").await;
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(RUNS_ON),
        r#"[["codex","superseded","small","medium"],["claude-code","active","large","medium"]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_switch_that_is_not_the_persons_leaves_what_was_held_for_their_own_word() {
    let runtime = led(&Arc::default()).await;
    runtime.script.then("lead", json!([{ "fail": "service" }]));
    runtime.say("Fix it").await;
    assert_eq!(runtime.turns(2).await, ["completed", "failed:transient"]);
    let switch = Switch {
        by_person: false,
        ..to("claude-code")
    };
    runtime.sessions().switch_agent(switch).await.unwrap();
    runtime.home.clock.advance(INPUT_QUIET).await;
    runtime.settled().await;
    assert_eq!(runtime.rows(INPUTS), r#"[["Fix it","queued",1]]"#);
    assert_eq!(runtime.script.played().prompts.len(), 2);
    // Their own word sends it, once, with what it takes over.
    runtime.say("Keep it small").await;
    runtime.turns(3).await;
    assert_eq!(
        runtime.rows(INPUTS),
        r#"[["Fix it","delivered",0],["Keep it small","delivered",0]]"#
    );
    assert_eq!(runtime.asked_with(2, "Keep it small"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_dictated_with_a_switch_is_heard_as_dictated() {
    let runtime = led(&Arc::default()).await;
    let switch = Switch {
        message: Some(Message {
            dictated: true,
            ..message(THREAD, "Carry on with the alter retry.")
        }),
        ..to("claude-code")
    };
    runtime.sessions().switch_agent(switch).await.unwrap();
    runtime.home.clock.advance(INPUT_QUIET).await;
    runtime.turns(2).await;
    assert_eq!(runtime.asked_with(1, "(Dictated"), 1);
}
