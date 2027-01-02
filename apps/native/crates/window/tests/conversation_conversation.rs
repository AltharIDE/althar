//! The renderer's `tests/renderer/shared/conversation/conversation.test.tsx`: who leads a conversation.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::SessionSummary;
use althar_store::testing::TestRuntime;
use althar_window::model::Scope;
use althar_window::shared::conversation::lead::{Choose, Lead, Saying};
use althar_window::shared::models::Choice;
use futures_lite::future::FutureExt;
use serde_json::json;

/// A lead on the thread, Claude Code on Opus, high.
fn held() -> SessionSummary {
    serde_json::from_value(json!({
        "id": "s1", "agentId": "claude-code", "agentName": "Claude Code", "model": "opus", "effort": "high",
        "models": [], "held": true, "state": "idle", "turnRunning": false, "turnStartedAt": null,
        "turnEndedAt": null, "background": [], "account": null, "context": null,
    }))
    .unwrap_or_else(|failed| panic!("a session: {failed}"))
}

fn codex() -> Choice {
    Choice::new("codex", Some("gpt-5.2-codex"), None)
}

/// Who leads a conversation, with the model's `choose` (the conversation's) a fake that keeps what it was asked.
fn leading() -> (TestRuntime, Lead, Rc<RefCell<Vec<Choice>>>) {
    let runtime = TestRuntime::new();
    let (scope, _) = Scope::counted(runtime.runtime());
    let asked = Rc::new(RefCell::new(Vec::new()));
    let kept = asked.clone();
    let choose: Choose = Rc::new(move |choice| {
        kept.borrow_mut().push(choice);
        async { true }.boxed_local()
    });
    (runtime, Lead::new(&scope, choose), asked)
}

fn say(lead: &Lead, session: Option<&SessionSummary>) -> Saying {
    lead.say(session)
}

#[test]
fn keeps_the_agent_taking_over_while_its_switch_is_on_its_way_moves_the_last_pick_made_on_it_then_as_it_lands_and_switches_once()
 {
    let (runtime, lead, choose) = leading();
    let session = held();
    let now = Some(&session);
    // Another agent's model, picked while the lead is on: it waits for what the person says next.
    lead.choose(now, codex());
    assert_eq!(lead.waiting(now), Some(codex()));
    let saying = say(&lead, now);
    assert_eq!(saying.to, Some(codex()));
    // Its switch on its way: the picker says the agent taking over, not the one going out.
    assert_eq!(lead.leading(now), Some(codex()));
    // Picks on it meanwhile wait for it, the last standing, and are shown at once; none goes to the lead going out.
    lead.choose(now, codex().with_effort(Some("high")));
    lead.choose(now, codex().with_effort(Some("extra-high")));
    assert_eq!(
        lead.leading(now),
        Some(codex().with_effort(Some("extra-high")))
    );
    runtime.run();
    assert!(choose.borrow().is_empty());
    // Said again meanwhile, it is no second switch.
    assert_eq!(say(&lead, now).to, None);
    assert!(choose.borrow().is_empty());
    // Althar has it: the last pick made on it meanwhile is moved to, once.
    saying.kept();
    runtime.run();
    assert_eq!(
        *choose.borrow(),
        vec![codex().with_effort(Some("extra-high"))]
    );
}

#[test]
fn gives_back_the_last_pick_made_on_the_agent_taking_over_where_its_switch_didnt_go() {
    let (runtime, lead, choose) = leading();
    let session = held();
    let now = Some(&session);
    lead.choose(now, codex());
    let saying = say(&lead, now);
    lead.choose(now, codex().with_effort(Some("low")));
    saying.back();
    // Not the pick sent, but the one made since: the person's last word on who takes over.
    assert_eq!(lead.waiting(now), Some(codex().with_effort(Some("low"))));
    runtime.run();
    assert!(choose.borrow().is_empty());
}

#[test]
fn spends_a_pick_made_with_no_lead_once_a_lead_is_on_and_an_agent_picked_to_take_over_once_the_lead_stops()
 {
    let (_runtime, lead, _choose) = leading();
    let sonnet = Choice::new("claude-code", Some("sonnet"), None);
    lead.choose(None, sonnet.clone());
    assert_eq!(lead.picked(None), Some(sonnet));
    // The lead it started is on: the picker says the lead as the runtime has it from here, never the pick made before.
    let on = held();
    assert_eq!(lead.picked(Some(&on)), None);
    lead.choose(Some(&on), codex());
    assert_eq!(lead.waiting(Some(&on)), Some(codex()));
    // The lead stops, and starts again: the agent picked to take over from the one that stopped doesn't come back with
    // it.
    let stopped = SessionSummary {
        held: false,
        ..held()
    };
    lead.see(Some(&stopped));
    assert_eq!(lead.waiting(Some(&on)), None);
}

#[test]
fn moves_a_pick_to_the_session_taking_the_thread_over_after_the_one_going_out_let_it_go() {
    let (runtime, lead, choose) = leading();
    let mut session = held();
    session.held = false;
    session.handover = Some(true);
    session.next_lead = Some(
        serde_json::from_value(
            json!({ "agentId": "codex", "model": "gpt-5.2-codex", "effort": null }),
        )
        .unwrap_or_else(|failed| panic!("a step: {failed}")),
    );
    let now = Some(&session);
    assert_eq!(lead.taking(now), Some(codex()));
    lead.choose(now, codex().with_effort(Some("high")));
    assert_eq!(lead.leading(now), Some(codex().with_effort(Some("high"))));
    runtime.run();
    assert_eq!(*choose.borrow(), vec![codex().with_effort(Some("high"))]);
}
