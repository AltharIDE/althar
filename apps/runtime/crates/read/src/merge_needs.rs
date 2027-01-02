//! What merging a change needs, each as it stands (packages/runtime/src/connections/codeHosts/mergeNeeds.ts), and what of
//! a change is in its way (packages/contracts/src/attention/standing.ts, packages/runtime/src/workspace/tasks/needsYou.ts).

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::json::{is_true, text};

/// A change as the contract has it, as JSON.
pub type Change = Map<String, Value>;

/// What a host's branch requires (`HostNeed`, packages/connectors).
#[derive(Clone, Debug, Deserialize)]
struct HostNeed {
    kind: String,
    state: String,
    #[serde(default, deserialize_with = "said")]
    have: Option<f64>,
    #[serde(default, deserialize_with = "said")]
    need: Option<f64>,
    #[serde(default, deserialize_with = "said")]
    who: Option<Vec<String>>,
    #[serde(default, deserialize_with = "said")]
    said: Option<String>,
}

/// A key that may be left out, and is never null.
fn said<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    from: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

/// Its host's requirements as last read (`MergeRules`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeRules {
    required_checks: Value,
    needs: Vec<HostNeed>,
    #[serde(default, deserialize_with = "said")]
    pub can_bypass_queue: Option<bool>,
}

const HOST_NEEDS: [&str; 9] = [
    "approvals",
    "code_owners",
    "changes_requested",
    "conversations",
    "up_to_date",
    "signatures",
    "linear_history",
    "merge_queue",
    "other",
];

/// The rules a snapshot keeps; none where they don't read.
pub fn rules_of(value: Option<&Value>) -> Option<MergeRules> {
    // `null` for the checks says the host can't tell, and one that isn't there doesn't read.
    value?.get("requiredChecks")?;
    let rules: MergeRules = serde_json::from_value(value?.clone()).ok()?;
    let required = match &rules.required_checks {
        Value::Null => true,
        Value::String(all) => all == "all",
        Value::Array(names) => names.iter().all(Value::is_string),
        _ => false,
    };
    let known = |need: &HostNeed| {
        HOST_NEEDS.contains(&need.kind.as_str())
            && ["met", "unmet", "waiting", "unknown"].contains(&need.state.as_str())
    };
    (required && rules.needs.iter().all(known)).then_some(rules)
}

/// A list of texts.
fn texts(value: Option<&Value>) -> Vec<&str> {
    let list = value.and_then(Value::as_array).into_iter().flatten();
    list.filter_map(Value::as_str).collect()
}

fn count(value: Option<&Value>) -> f64 {
    value.and_then(Value::as_f64).unwrap_or(0.0)
}

fn failed(state: &str) -> bool {
    state == "failed" || state == "cancelled"
}

fn running(state: &str) -> bool {
    state == "queued" || state == "running"
}

/// A head's checks, by name and state.
fn runs(checks: &Value) -> Vec<(&str, &str)> {
    let list = checks.get("list").and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .map(|check| (text(check, "name"), text(check, "state")))
        .collect()
}

/// Its required checks: all passed, one failed, or some still to finish, named; a required one that hasn't started is
/// still to finish. Where the host names the required ones, the others are apart and hold nothing back; where it says all
/// of them, or can't say, every check counts.
fn checks_need(checks: Option<&Value>, required: &Value) -> Value {
    let Some(checks) = checks.filter(|checks| !checks.is_null()) else {
        return json!({ "kind": "checks", "state": "unknown" });
    };
    let runs = runs(checks);
    let named: Option<Vec<&str>> = required.is_array().then(|| texts(Some(required)));
    let is_named = |name: &str| named.as_ref().is_none_or(|named| named.contains(&name));
    let counted: Vec<_> = runs.iter().filter(|(name, _)| is_named(name)).collect();
    let missing = named
        .iter()
        .flatten()
        .filter(|name| !runs.iter().any(|(run, _)| run == *name));
    let failing: Vec<&str> = (counted.iter())
        .filter(|(_, state)| failed(state))
        .map(|(name, _)| *name)
        .collect();
    let pending: Vec<&str> = (counted.iter())
        .filter(|(_, state)| running(state))
        .map(|(name, _)| *name)
        .chain(missing.copied())
        .collect();
    let done = |state: &str| !failed(state) && !running(state);
    // Named, each counts once, passed where every run of that name did (two workflows may run a job of the same name).
    let have = match &named {
        None => counted.iter().filter(|(_, state)| done(state)).count(),
        Some(named) => (named.iter())
            .filter(|name| {
                let mut its = counted.iter().filter(|(run, _)| run == *name).peekable();
                its.peek().is_some() && its.all(|(_, state)| done(state))
            })
            .count(),
    };
    // None run yet: every check that will run is to come, if the host holds it to them; where it can't say, Althar can't
    // either.
    let none = named.is_none() && counted.is_empty();
    let state = if !failing.is_empty() {
        "unmet"
    } else if !pending.is_empty() || (none && required == "all") {
        "waiting"
    } else if none && text(checks, "outcome") != "passed" {
        "unknown"
    } else {
        "met"
    };
    let need = named.as_ref().map_or(counted.len(), Vec::len);
    let mut said = json!({ "kind": "checks", "state": state, "have": have, "need": need });
    if !failing.is_empty() {
        said["who"] = json!(failing);
    } else if !pending.is_empty() {
        said["who"] = json!(pending);
    }
    if let Some(named) = &named {
        said["required"] = json!(named);
        let others: Vec<_> = runs
            .iter()
            .filter(|(name, _)| !named.contains(name))
            .collect();
        if !others.is_empty() {
            let of =
                |is: &dyn Fn(&str) -> bool| others.iter().filter(|(_, state)| is(state)).count();
            let failing: Vec<&str> = (others.iter())
                .filter(|(_, state)| failed(state))
                .map(|(name, _)| *name)
                .collect();
            said["apart"] =
                json!({ "passed": of(&done), "failed": failing, "running": of(&running) });
        }
    }
    said
}

/// How many commits are here and not on its pull request, once its branch's head here is known.
fn unpushed(change: &Change) -> f64 {
    let known = change.get("localHead").is_some_and(|head| !head.is_null());
    if known {
        count(change.get("unpushed"))
    } else {
        0.0
    }
}

fn parted(change: &Change) -> bool {
    change
        .get("diverged")
        .is_some_and(|diverged| !diverged.is_null())
}

/// Its commits wait for Ship, which alone sends them up.
fn for_ship(change: &Change) -> bool {
    change
        .get("pushing")
        .is_some_and(|pushing| is_true(pushing, "ship"))
}

/// Its commits go up on their own as its lead's turn ends, and nothing held them.
fn on_their_way(change: &Change) -> bool {
    change
        .get("pushing")
        .is_some_and(|pushing| pushing.get("held").is_none_or(Value::is_null))
}

/// What of its lead's is left to push.
fn pushed_need(change: &Change) -> Value {
    if parted(change) {
        return json!({ "kind": "pushed", "state": "unmet" });
    }
    let commits = unpushed(change);
    if commits <= 0.0 {
        return json!({ "kind": "pushed", "state": "met" });
    }
    let have = change.get("unpushed");
    if for_ship(change) {
        let words = if commits == 1.0 {
            "1 commit".to_owned()
        } else {
            format!("{commits} commits")
        };
        return json!({ "kind": "pushed", "state": "unmet", "have": have, "said": format!("{words} not shipped") });
    }
    let state = if on_their_way(change) {
        "waiting"
    } else {
        "unmet"
    };
    json!({ "kind": "pushed", "state": state, "have": have })
}

/// The whole list for an open change whose host said what merging it needs.
pub fn needs_of(change: &Change, rules: &MergeRules) -> Vec<Value> {
    let of = |kinds: &[&str]| -> Vec<Value> {
        let its = (rules.needs.iter()).filter(|need| kinds.contains(&need.kind.as_str()));
        its.map(|need| {
            let mut said = json!({ "kind": need.kind, "state": need.state });
            for (key, value) in [("have", need.have), ("need", need.need)] {
                if let Some(value) = value {
                    said[key] = json!(value);
                }
            }
            if let Some(who) = &need.who {
                said["who"] = json!(who);
            }
            if let Some(words) = &need.said {
                said["said"] = json!(words);
            }
            said
        })
        .collect()
    };
    let conflicts = match change.get("conflicts") {
        Some(Value::Bool(true)) => "unmet",
        Some(Value::Bool(false)) => "met",
        _ => "unknown",
    };
    let draft = change.get("draft") == Some(&Value::Bool(true));
    let mut needs = vec![checks_need(change.get("checks"), &rules.required_checks)];
    needs.extend(of(&HOST_NEEDS[..5]));
    needs.push(json!({ "kind": "conflicts", "state": conflicts }));
    needs.push(json!({ "kind": "draft", "state": if draft { "unmet" } else { "met" } }));
    needs.push(pushed_need(change));
    needs.extend(of(&HOST_NEEDS[5..]));
    needs
}

/// Its list again once what is left to push here is known: only that line changes.
pub fn with_pushed(change: &mut Change) {
    let pushed = pushed_need(change);
    let needs = change.get_mut("needs").and_then(Value::as_array_mut);
    for need in needs.into_iter().flatten() {
        if text(need, "kind") == "pushed" {
            *need = pushed.clone();
        }
    }
}

/// A head's checks that failed or were cancelled, those its host requires apart from the others, which hold nothing back.
pub struct CheckFailures {
    pub failed: f64,
    pub cancelled: usize,
    /// The head's outcome as far as the checks that count go.
    pub outcome: String,
}

pub fn check_failures(change: &Change) -> CheckFailures {
    let Some(checks) = change.get("checks").filter(|checks| !checks.is_null()) else {
        return CheckFailures {
            failed: 0.0,
            cancelled: 0,
            outcome: "none".to_owned(),
        };
    };
    let needs = change.get("needs").and_then(Value::as_array);
    let required = (needs.into_iter().flatten())
        .find(|need| text(need, "kind") == "checks")
        .and_then(|need| need.get("required"));
    let named: Option<Vec<&str>> = required.map(|required| texts(Some(required)));
    let counts = |name: &str| named.as_ref().is_none_or(|named| named.contains(&name));
    let runs = runs(checks);
    let failed = match &named {
        None => count(checks.get("failed")),
        Some(_) => {
            let failing = texts(checks.get("failing"));
            failing.into_iter().filter(|name| counts(name)).count() as f64
        }
    };
    let cancelled = (runs.iter())
        .filter(|(name, state)| *state == "cancelled" && counts(name))
        .count();
    let missing = (named.iter().flatten()).any(|name| !runs.iter().any(|(run, _)| run == name));
    // Failed only on others: passed, or, while a required one hasn't reported yet, still to come.
    let outcome = match text(checks, "outcome") {
        "failed" if failed == 0.0 && cancelled == 0 => {
            if missing {
                "running"
            } else {
                "passed"
            }
        }
        other => other,
    };
    CheckFailures {
        failed,
        cancelled,
        outcome: outcome.to_owned(),
    }
}

pub fn is_open(change: &Change) -> bool {
    change.get("state").and_then(Value::as_str) == Some("open")
}

fn conflicts(change: &Change) -> bool {
    change.get("conflicts") == Some(&Value::Bool(true))
}

fn checks_outcome(change: &Change) -> Option<&str> {
    let checks = change.get("checks").filter(|checks| !checks.is_null())?;
    Some(text(checks, "outcome"))
}

fn checks_running(change: &Change) -> bool {
    let running = change
        .get("checks")
        .map_or(0.0, |checks| count(checks.get("running")));
    running > 0.0 || checks_outcome(change) == Some("running")
}

/// What stands between a ready change's open pull request and merging it, most pressing first (`standingOf`'s blockers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocker {
    /// The branch here and the pull request have parted.
    Parted,
    /// Commits here the person pushes.
    Unpushed,
    /// Commits here that go up on their own as the lead's turn ends.
    Going,
    /// Commits here that Ship alone sends up.
    Shipping,
    Conflict,
    Failed,
    Running,
    Cancelled,
}

pub fn blockers(change: &Change) -> Vec<Blocker> {
    let mut blockers = Vec::new();
    if parted(change) {
        blockers.push(Blocker::Parted);
    } else if unpushed(change) > 0.0 {
        blockers.push(if for_ship(change) {
            Blocker::Shipping
        } else if on_their_way(change) {
            Blocker::Going
        } else {
            Blocker::Unpushed
        });
    }
    if conflicts(change) {
        blockers.push(Blocker::Conflict);
    }
    let failures = check_failures(change);
    let has_checks = checks_outcome(change).is_some();
    // The checks say one thing: one failed, or they're still running, or, once done, one was cancelled.
    if has_checks && failures.failed > 0.0 {
        blockers.push(Blocker::Failed);
    } else if has_checks && (checks_running(change) || failures.outcome == "running") {
        blockers.push(Blocker::Running);
    } else if failures.cancelled > 0 {
        blockers.push(Blocker::Cancelled);
    }
    blockers
}

/// Whether nothing in the way of an open change is before the person: its checks only run, or its commits go up on their
/// own, or nothing at all (`standingOf`'s blockers, each `running` or `going`).
pub fn goes_by_itself(change: &Change) -> bool {
    let goes = |blocker: &Blocker| matches!(blocker, Blocker::Running | Blocker::Going);
    is_open(change) && blockers(change).iter().all(goes)
}

/// What the open pull request goes on to by itself, before anything is the person's (`byItself`).
pub fn by_itself(
    change: Option<&Change>,
    failures_go: bool,
    checks_appearing: bool,
) -> Option<&'static str> {
    let change = change.filter(|change| is_open(change) && !parted(change))?;
    if unpushed(change) > 0.0 {
        return on_their_way(change).then_some("pushing");
    }
    if conflicts(change) || (check_failures(change).failed > 0.0 && !failures_go) {
        return None;
    }
    let outcome = checks_outcome(change);
    // A recorded push in a repository with CI may have no check read at all yet, or an empty first read.
    let none_yet = outcome.is_none_or(|outcome| outcome == "none");
    let runs = (none_yet && checks_appearing) || (outcome.is_some() && checks_running(change));
    runs.then_some("checks_running")
}

/// Whether an open pull request can be merged as it stands (`isMergeable`).
pub fn is_mergeable(change: Option<&Change>) -> bool {
    let Some(change) = change.filter(|change| is_open(change)) else {
        return false;
    };
    let is = |key: &str| change.get(key) == Some(&Value::Bool(true));
    if is("draft") || is("queued") || parted(change) || conflicts(change) || unpushed(change) > 0.0
    {
        return false;
    }
    let checks = change.get("checks").filter(|checks| !checks.is_null());
    let Some(checks) = checks else { return false };
    // Only checks its host doesn't require failed: as good as passed.
    check_failures(change).outcome == "passed"
        && count(checks.get("running")) == 0.0
        && !held_back(change.get("needs"))
}

/// Whether anything on the list holds a merge back now. Its merge queue is how it merges, not a hold.
fn held_back(needs: Option<&Value>) -> bool {
    let needs = needs.and_then(Value::as_array).into_iter().flatten();
    needs
        .filter(|need| text(need, "kind") != "merge_queue")
        .any(|need| ["unmet", "waiting"].contains(&text(need, "state")))
}
