//! Reaching this computer from anywhere (`useRelay.ts`): how the workspace's relay stands, its switch and its new key, each
//! shown at once, and when a phone missed the workspace.

mod support;

use althar_client::Failed;
use althar_client::reads::keys;
use althar_contract::{ApiError, Lane, RelayReach, RelayReachState};
use althar_window::shared::relay::model::{RelayModel, missed_when};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use support::{Opened, opened};

fn reach(state: &str, on: bool) -> Value {
    json!({ "switchable": true, "on": on, "state": state })
}

fn answers(on: &Opened, tag: &str, answer: Value) {
    on.calls.answer(tag, move |_| Ok(answer.clone()));
}

fn shown(on: &Opened, state: Value) -> std::rc::Rc<RelayModel> {
    answers(on, "GetCloudAccount", json!({ "person": null }));
    answers(on, "GetRelayReach", state);
    let model = RelayModel::new(on.workspace.clone(), &on.scope);
    model.set_shown(true);
    on.runtime.run();
    model
}

fn state(reach: Option<RelayReach>) -> Option<RelayReachState> {
    reach.map(|reach| reach.state)
}

#[test]
fn says_when_a_phone_missed_the_workspace_as_a_person_would() {
    let zone = TimeZone::UTC;
    let at = |day, hour, minute| {
        let there = date(2025, 1, day).at(hour, minute, 0, 0);
        TimeZone::UTC.to_timestamp(there).unwrap()
    };
    let now = at(9, 15, 40);
    let missed = |then: jiff::Timestamp| missed_when(then.as_millisecond(), now, &zone);
    assert_eq!(missed(at(9, 8, 12)), "today at 8:12");
    assert_eq!(missed(at(5, 8, 12)), "on 5 Jan at 8:12");
}

#[test]
fn offers_none_where_the_workspace_runs_no_relay() {
    let on = opened();
    let model = shown(
        &on,
        json!({ "switchable": false, "on": false, "state": "off" }),
    );
    assert_eq!(model.reach(), None);
}

#[test]
fn turns_on_at_once_whatever_a_round_answers_meanwhile_then_as_the_workspace_says() {
    let on = opened();
    let model = shown(&on, reach("off", false));
    assert_eq!(state(model.reach()), Some(RelayReachState::Off));

    on.calls.hold("SetRelayReach");
    answers(&on, "SetRelayReach", reach("connecting", true));
    model.set(true);
    assert_eq!(state(model.reach()), Some(RelayReachState::Connecting));

    // A round that answers with what it was before the press reached the workspace doesn't take the press back.
    on.workspace
        .reads()
        .refetch(&keys::relay_reach().key, Lane::Background);
    on.runtime.run();
    assert_eq!(state(model.reach()), Some(RelayReachState::Connecting));

    answers(&on, "GetRelayReach", reach("on", true));
    assert!(on.calls.let_go("SetRelayReach"));
    on.runtime.run();
    assert_eq!(on.calls.made_of("SetRelayReach")[0]["on"], true);
    assert_eq!(state(model.reach()), Some(RelayReachState::On));
}

#[test]
fn goes_back_with_a_line_where_the_workspace_refuses() {
    let on = opened();
    let model = shown(&on, reach("copied", true));
    on.calls.answer("NewRelayKey", |_| {
        let code = serde_json::from_value(json!({ "_tag": "CloudRefused", "why": "unreachable" }));
        Err(Failed::of(ApiError::coded(code.unwrap(), "Refused.")))
    });
    model.new_key();
    assert_eq!(state(model.reach()), Some(RelayReachState::Connecting));
    on.runtime.run();
    assert_eq!(state(model.reach()), Some(RelayReachState::Copied));
    assert!(model.problem().is_some());
}

#[test]
fn reads_nothing_until_it_is_shown() {
    let on = opened();
    let _model = RelayModel::new(on.workspace.clone(), &on.scope);
    on.runtime.run();
    assert!(on.calls.made_of("GetRelayReach").is_empty());
    assert!(on.calls.made_of("GetCloudAccount").is_empty());
}
