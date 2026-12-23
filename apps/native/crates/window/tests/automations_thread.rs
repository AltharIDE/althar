//! An automation's card in the coordinator's thread, as it is pressed (`automations.test.tsx`).

mod support;

use std::rc::Rc;

use althar_contract::{AutomationState, ErrorCode, ErrorCodeRulesChanged, HeardAutomationCard};
use althar_window::features::automations::thread::{AutomationInThread, Stage};
use serde_json::{Value, json};

use support::{Opened, opened};

fn definition() -> Value {
    json!({
        "name": "Morning review", "prompt": "Review the pull requests opened since yesterday.",
        "schedule": { "every": "week", "days": [1, 2, 3, 4, 5], "at": "09:00" }, "zone": "Europe/London",
        "lead": { "agentId": "claude-code", "model": null, "effort": null }, "work": { "kind": "review" },
        "allowEverything": true, "minutes": 45, "late": "once",
    })
}

/// What `tag` was asked, without its command's id.
fn asked(opened: &Opened, tag: &str) -> Vec<Value> {
    let mut made = opened.calls.made_of(tag);
    for one in &mut made {
        one.as_object_mut().expect("a payload").remove("commandId");
    }
    made
}

/* ---- its card in the coordinator's thread ---- */

fn card(over: Value) -> HeardAutomationCard {
    let mut card = json!({
        "ask": null, "automationId": "auto1", "definition": definition(), "nextAt": null, "revision": 4,
        "state": "proposed", "was": null,
    });
    let all = card.as_object_mut().expect("a card");
    all.extend(over.as_object().expect("a card").clone());
    serde_json::from_value(card).expect("a card the contract reads")
}

fn in_thread(over: Value) -> (Opened, Rc<AutomationInThread>) {
    let opened = opened();
    let shown = AutomationInThread::new(
        opened.workspace.clone(),
        "p1",
        "it1",
        card(over),
        &opened.scope,
    );
    (opened, shown)
}

#[test]
fn a_proposed_one_folds_to_its_line_as_it_is_turned_on_and_holds_until_its_card_says_so() {
    let (opened, shown) = in_thread(json!({}));
    opened.calls.accept("TurnOnAutomation");
    assert_eq!(shown.stage(), Stage::Proposed);
    shown.turn_on();
    assert_eq!(shown.stage(), Stage::Line);
    // A card that comes back before the answer changes nothing of it.
    shown.set_card(&card(json!({ "nextAt": "2026-09-30T09:00:00.000Z" })));
    assert_eq!(shown.stage(), Stage::Line);
    opened.runtime.run();
    assert_eq!(
        asked(&opened, "TurnOnAutomation"),
        [json!({ "automationId": "auto1", "itemId": "it1", "revision": 4 })]
    );
    assert_eq!(shown.stage(), Stage::Line);
    // The first after the answer says it from then.
    shown.set_card(&card(json!({ "state": "paused" })));
    assert_eq!(shown.card().state, AutomationState::Paused);
}

#[test]
fn one_refused_goes_back_to_what_it_was_saying_why() {
    let (opened, shown) = in_thread(json!({}));
    opened.calls.refuse(
        "TurnOnAutomation",
        ErrorCode::RulesChanged(ErrorCodeRulesChanged::default()),
    );
    shown.turn_on();
    opened.runtime.run();
    assert_eq!(shown.stage(), Stage::Proposed);
    assert!(shown.error().is_some());
    // The next press says nothing of the last.
    opened.calls.accept("RunAutomationNow");
    shown.try_once();
    assert_eq!(shown.error(), None);
    // What can't be foreseen stays pressed until the card comes back.
    opened.runtime.run();
    assert!(shown.busy());
    shown.set_card(&card(json!({ "revision": 5 })));
    assert!(!shown.busy());
}

#[test]
fn one_changed_by_the_coordinator_is_undone_and_one_asked_for_is_answered() {
    let mut was = definition();
    was["minutes"] = json!(90);
    let (opened, shown) = in_thread(json!({ "state": "on", "was": was }));
    opened.calls.accept("UndoAutomationChange");
    assert_eq!(shown.stage(), Stage::Changed);
    shown.undo();
    assert_eq!(shown.stage(), Stage::Line);
    assert_eq!(shown.card().definition.minutes, 90);
    opened.runtime.run();
    assert_eq!(
        asked(&opened, "UndoAutomationChange"),
        [json!({ "itemId": "it1" })]
    );

    let (opened, shown) =
        in_thread(json!({ "state": "paused", "ask": { "what": "resume", "done": false } }));
    opened.calls.accept("TurnOnAutomation");
    assert_eq!(shown.stage(), Stage::Asks);
    shown.answer();
    assert!(shown.card().ask.is_some_and(|ask| ask.done));
    opened.runtime.run();
    assert_eq!(asked(&opened, "TurnOnAutomation").len(), 1);
}

#[test]
fn turned_on_as_it_is_changed_its_card_waits_for_the_change() {
    let (opened, shown) = in_thread(json!({}));
    opened.calls.hold("ChangeAutomation");
    opened.calls.accept("ChangeAutomation");
    opened.calls.accept("TurnOnAutomation");
    let mut next = shown.card().definition;
    next.name = "Evening review".to_owned();
    shown.change(next);
    assert!(!shown.busy());
    shown.turn_on();
    assert_eq!(shown.stage(), Stage::Line);
    opened.runtime.run();
    assert_eq!(asked(&opened, "TurnOnAutomation").len(), 0);
    opened.calls.let_go("ChangeAutomation");
    opened.runtime.run();
    assert_eq!(
        asked(&opened, "TurnOnAutomation"),
        [json!({ "automationId": "auto1", "itemId": "it1", "revision": 5 })]
    );
}
