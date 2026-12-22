//! The ways on a step that needs the person offers, by what went wrong, and who could take over one a usage limit stopped
//! or holds (`features/task/calls/stuckCall.test.tsx`, `limitCall.test.tsx`).

use althar_contract::{AgentStatus, HeldForLimit, StuckStep};
use althar_window::features::task::stuck::{
    Fix, HandOn, Way, handed_to, held_limit, limit_options, limited_of, ways_for,
};
use althar_window::shared::models::model_names::ModelNames;
use serde_json::{Value, json};

fn stuck(step: &str, why: &str) -> StuckStep {
    serde_json::from_value(json!({
        "step": step, "why": why, "agentId": "codex", "detail": null, "round": 1, "open": 0,
    }))
    .unwrap()
}

fn agent(id: &str, name: &str, accounts: Value) -> AgentStatus {
    serde_json::from_value(json!({
        "id": id, "name": name, "installed": true, "version": "1.0", "kept": false,
        "login": "", "guide": null, "problem": null, "signIn": "signed_in", "download": null,
        "addsAccounts": true, "ways": [], "accounts": accounts,
    }))
    .unwrap()
}

fn account(id: &str, name: &str, over: Value) -> Value {
    let mut base = json!({
        "id": id, "name": name, "signIn": "signed_in", "home": null, "outUntil": null,
        "paidBy": "plan",
    });
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn agents() -> Vec<AgentStatus> {
    vec![
        agent(
            "codex",
            "Codex",
            json!([
                account("c1", "Work", json!({})),
                account(
                    "c2",
                    "Home",
                    json!({ "outUntil": "2026-10-07T15:00:00.000Z" })
                ),
            ]),
        ),
        agent(
            "claude-code",
            "Claude Code",
            json!([account("a1", "Own", json!({ "paidBy": "key" }))]),
        ),
        agent(
            "gemini",
            "Gemini",
            json!([account("g1", "Own", json!({ "signIn": "signed_out" }))]),
        ),
    ]
}

#[test]
fn tells_the_lead_only_where_its_own_work_went_wrong() {
    for why in ["no_report", "round_limit", "stalled", "looping", "refused"] {
        let ways = ways_for(&stuck("implement", why));
        assert_eq!(
            (ways.primary, ways.offers(Way::Tell)),
            (Way::Tell, true),
            "{why}"
        );
        assert!(!ways_for(&stuck("review", why)).offers(Way::Tell), "{why}");
    }
    for why in ["session_ended", "transient", "failed_to_start", "restarted"] {
        let ways = ways_for(&stuck("implement", why));
        assert_eq!(
            (ways.primary, ways.offers(Way::Tell)),
            (Way::Again, false),
            "{why}"
        );
    }
}

#[test]
fn puts_right_first_what_a_try_again_cant_help() {
    let fix = |step, why| ways_for(&stuck(step, why)).fix;
    assert_eq!(fix("implement", "signed_out"), Some(Fix::SignIn));
    assert_eq!(fix("review", "not_installed"), Some(Fix::Install));
    assert_eq!(fix("implement", "local_cause"), Some(Fix::Coordinator));
    assert_eq!(fix("publish", "not_connected"), Some(Fix::Connect));
    assert_eq!(fix("publish", "push_refused"), Some(Fix::Hosts));
    assert_eq!(fix("implement", "not_connected"), None);
}

#[test]
fn never_hands_on_the_pull_request_which_althar_opens_itself() {
    assert!(!ways_for(&stuck("publish", "restarted")).offers(Way::Retry));
    assert!(HandOn::of(&stuck("publish", "restarted"), &[], &agents(), None).is_none());
}

#[test]
fn offers_the_accounts_signed_in_marking_one_out_of_usage() {
    let agents = agents();
    let held: HeldForLimit = serde_json::from_value(json!({
        "agentId": "codex", "accountId": "c1", "until": "2026-10-07T14:00:00.000Z",
    }))
    .unwrap();
    let limit = held_limit(&held, &agents);
    let options = limit_options(
        &limit.choices,
        &agents,
        &ModelNames::new(None, Some(&agents)),
        "2026-10-07T12:00:00Z".parse().unwrap(),
    );
    let offered: Vec<(&str, bool)> = options
        .iter()
        .map(|option| (option.id.as_str(), option.back.is_some()))
        .collect();
    assert_eq!(offered, [("codex:c2", true), ("claude-code:a1", false)]);
    assert_eq!(
        handed_to(&options[1].choice),
        json!({ "kind": "retry", "agentId": "claude-code", "accountId": "a1" })
    );
    // Named by its account only where its agent has several.
    assert!(limited_of(&agents, "Codex", Some("c1")).contains("Work"));
    assert_eq!(
        limited_of(&agents, "Claude Code", Some("a1")),
        "Claude Code"
    );
}

#[test]
fn takes_every_account_but_the_agents_own_where_a_hold_names_no_account() {
    let held: HeldForLimit = serde_json::from_value(json!({
        "agentId": "codex", "until": "2026-10-07T14:00:00.000Z",
    }))
    .unwrap();
    let choices = held_limit(&held, &agents()).choices;
    let ids: Vec<&str> = choices.iter().map(|one| one.account_id.as_str()).collect();
    assert_eq!(ids, ["a1", "g1"]);
}
