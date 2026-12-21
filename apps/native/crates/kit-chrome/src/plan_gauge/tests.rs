//! `PlanGauge`'s stories' plays (it has no test file of its own on the web): the gauge's name, what the peek says
//! of each standing, a row that opens to its accounts, and the sign-ins.

use std::{cell::RefCell, rc::Rc};

use althar_words::words;
use gpui_kit::{IntoElement as _, Role};
use serde_json::json;

use super::{
    PlanAgent, PlanGauge, PlanGaugeProps, level_of, plan::UsageTone, steps_used, usage_tone,
};
use crate::offline::harness;

fn agent(value: serde_json::Value) -> PlanAgent {
    serde_json::from_value(value).expect("an agent")
}

fn claude() -> PlanAgent {
    agent(json!({
        "id": "claude-code", "name": "Claude Code", "left": 62, "limit": "five-hour limit",
        "until": "17:00", "account": null, "accounts": [],
    }))
}

fn codex(left: u32) -> PlanAgent {
    agent(json!({
        "id": "codex", "name": "Codex", "left": left, "limit": "five-hour limit",
        "until": "14:00", "account": null, "accounts": [],
    }))
}

fn two_accounts() -> PlanAgent {
    agent(json!({
        "id": "claude-code", "name": "Claude Code", "left": 41, "limit": "weekly limit",
        "until": "Fri 09:00", "account": "Personal",
        "accounts": [
            { "id": "p", "name": "Personal", "age": "Last read 2 hours ago", "fault": null,
              "windows": [{ "id": "w", "label": "Week", "left": 41, "until": "Fri 09:00" }] },
            { "id": "w", "name": "Work", "age": null, "fault": null,
              "windows": [{ "id": "w", "label": "Week", "left": 0, "until": "Mon 09:00" }] },
        ],
    }))
}

fn gauge(
    agents: Vec<PlanAgent>,
    open: bool,
) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement {
    move |_, _| {
        PlanGauge::new(
            "plan",
            PlanGaugeProps {
                agents: agents.clone(),
                default_open: open,
                ..PlanGaugeProps::default()
            },
        )
        .into_any_element()
    }
}

#[test]
fn lights_a_step_as_soon_as_it_is_begun() {
    assert_eq!(steps_used(100., 5), 0);
    assert_eq!(steps_used(99., 5), 1);
    assert_eq!(steps_used(62., 5), 2);
    assert_eq!(steps_used(0., 5), 5);
}

#[test]
fn a_window_runs_down_through_its_tones() {
    assert_eq!(usage_tone(51.), UsageTone::Plenty);
    assert_eq!(usage_tone(50.), UsageTone::Half);
    assert_eq!(usage_tone(25.), UsageTone::Low);
    assert_eq!(usage_tone(10.), UsageTone::Critical);
    assert_eq!(usage_tone(5.), UsageTone::Last);
}

#[test]
fn says_how_the_plans_stand_by_the_agent_with_least_room_that_can_run() {
    let t = words().kit.chrome.plan_peek;
    assert_eq!(level_of(&[claude()], &t), t.level.plenty);
    assert_eq!(level_of(&[codex(3), claude()], &t), t.level.nearly("Codex"));
    assert_eq!(level_of(&[codex(30)], &t), t.level.down("Codex"));
    assert_eq!(level_of(&[codex(0)], &t), t.level.out("Codex"));
    assert_eq!(level_of(&[], &t), t.level.nothing);
    // A stopped agent's figure counts for nothing: the next that can run is the figure.
    let mut stopped = codex(3);
    stopped.stopped = Some("Signed out".into());
    assert_eq!(level_of(&[stopped.clone(), claude()], &t), t.level.plenty);
    assert_eq!(level_of(&[stopped], &t), t.level.stopped("Codex"));
}

/// `Plenty`: the button is named by the figure that counts.
#[test]
fn the_button_is_named_by_the_figure_that_counts() {
    let mut app = harness::app();
    let cx = harness::open(&mut app, gauge(vec![claude(), codex(80)], false));
    harness::node(
        cx,
        Role::Button,
        "Plan usage: Claude Code has 62% left, until 17:00",
    );
}

/// `AllSignedOut`'s name, with no figure: the heading, then how the plans stand.
#[test]
fn with_no_figure_the_button_says_how_the_plans_stand() {
    let t = words().kit.chrome;
    let mut app = harness::app();
    let cx = harness::open(&mut app, gauge(Vec::new(), false));
    let name = t
        .plan_gauge
        .level(t.plan_peek.heading, t.plan_peek.level.nothing);
    harness::node(cx, Role::Button, &name);
}

/// `Open`: a heading and a row per agent, which says what its figure is of until it opens to a card for each account.
#[test]
fn a_row_opens_in_place_to_a_card_for_each_account() {
    let mut app = harness::app();
    let cx = harness::open(&mut app, gauge(vec![codex(3), two_accounts()], true));
    harness::after(althar_tokens::ENTER, cx);
    harness::node(cx, Role::Heading, "Plan usage");
    let texts = harness::texts(cx).join(" ");
    assert!(texts.contains("Personal · Weekly limit · until Fri 09:00"));
    assert!(!texts.contains("Codex is nearly out"));
    let row = harness::node(
        cx,
        Role::Button,
        "Claude Code 41% left Personal · Weekly limit · until Fri 09:00",
    );
    harness::click(harness::middle(&row), cx);
    harness::after(althar_tokens::ENTER, cx);
    let texts = harness::texts(cx).join(" ");
    assert!(!texts.contains("Personal · Weekly limit · until Fri 09:00"));
    harness::node(cx, Role::Group, "Personal");
    harness::node(cx, Role::Group, "Work");
    assert!(texts.contains("Last read 2 hours ago"));
    assert!(texts.contains("Out"));
}

/// `SignedOut`: a row a sign-in stops has its own button, which says which agent.
#[test]
fn a_stopped_agent_is_signed_in_again_from_its_row() {
    let told = Rc::new(RefCell::new(Vec::<(String, Option<String>)>::new()));
    let mut stopped = codex(80);
    stopped.stopped = Some("Signed out".into());
    stopped.sign_in = true;
    let agents = vec![claude(), stopped];
    let heard = told.clone();
    let mut app = harness::app();
    let cx = harness::open(&mut app, move |_, _| {
        let heard = heard.clone();
        PlanGauge::new(
            "plan",
            PlanGaugeProps {
                agents: agents.clone(),
                default_open: true,
                ..PlanGaugeProps::default()
            },
        )
        .on_sign_in(move |agent, account, _, _| {
            heard
                .borrow_mut()
                .push((agent.to_owned(), account.map(str::to_owned)));
        })
        .into_any_element()
    });
    harness::after(althar_tokens::ENTER, cx);
    let button = harness::node(cx, Role::Button, "Sign in again");
    harness::click(harness::middle(&button), cx);
    assert_eq!(*told.borrow(), [("codex".to_owned(), None)]);
}
