//! A search for issues as Linear's `IssueFilter` takes it.

use althar_kit::js::{is_space, trim};
use serde_json::{Value, json};

use super::answers::priority_number;
use crate::dates::{date_parse, iso};
use crate::json::{Num, number_in};
use crate::model::{IssueQuery, IssueState, StatusCategory};

althar_kit::js::patterns! {
    /// A key as Linear's: its team's key and its number.
    KEY = any_case(r"^([A-Z][A-Z0-9]*)-([0-9]+)$");
}

/// A key as Linear writes it, however it was typed: mer-231 is MER-231. Anything else goes as it is.
pub(super) fn key_of(reference: &str) -> String {
    if KEY.test(reference) {
        reference.to_uppercase()
    } else {
        reference.to_owned()
    }
}

/// A key's team, and its number there.
#[derive(Clone, PartialEq)]
pub(super) struct KeyParts {
    team: String,
    number: Num,
}

/// A key as Linear's, in any case: MER-231. Anything else is no Linear issue's.
pub(super) fn key_parts_of(typed: &str) -> Option<KeyParts> {
    let [_, team, number] = KEY.exec::<3>(trim(typed))?;
    Some(KeyParts {
        team: team?.to_uppercase(),
        number: Num(number_in(number?)?),
    })
}

/// Each once, in the order they come.
fn once<T: PartialEq>(all: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut each = Vec::new();
    for one in all {
        if !each.contains(&one) {
            each.push(one);
        }
    }
    each
}

fn alike(name: &str) -> Value {
    json!({ "eqIgnoreCase": trim(name) })
}

/// The issues of keys, by team: one clause for each team's numbers.
fn keys_clause(keys: &[KeyParts]) -> Value {
    let teams = once(keys.iter().map(|key| &key.team));
    let clause = |team: &String| {
        let of = keys.iter().filter(|key| key.team == *team);
        let numbers = once(of.map(|key| key.number));
        json!({ "team": { "key": { "eqIgnoreCase": team } }, "number": { "in": numbers } })
    };
    json!({ "or": teams.into_iter().map(clause).collect::<Vec<_>>() })
}

/// A moment or a day, ISO 8601, as a moment in UTC: a day is from its start. One that doesn't read goes as it is.
fn moment_of(since: &str) -> String {
    let at = date_parse(trim(since)).and_then(iso);
    at.unwrap_or_else(|| since.to_owned())
}

/// A cycle by its words: the one under way, a number, or a name.
fn cycle_clause(cycle: &str) -> Value {
    let typed = trim(cycle);
    if typed.to_lowercase() == "current" {
        return json!({ "isActive": { "eq": true } });
    }
    let whole = !typed.is_empty() && typed.bytes().all(|digit| digit.is_ascii_digit());
    match number_in(typed).filter(|_| whole) {
        Some(number) => json!({ "number": { "eq": Num(number) } }),
        None => json!({ "name": alike(typed) }),
    }
}

/// A state type for each category, as Linear names them.
fn state_type(category: StatusCategory) -> &'static str {
    match category {
        StatusCategory::Triage => "triage",
        StatusCategory::Backlog => "backlog",
        StatusCategory::Todo => "unstarted",
        StatusCategory::Started => "started",
        StatusCategory::Done => "completed",
        StatusCategory::Cancelled => "canceled",
    }
}

/// Those in one of the statuses wanted, where any is.
fn status_clause(query: &IssueQuery) -> Option<Value> {
    let wanted = query.status.as_ref()?;
    let names = wanted.names.iter();
    let mut any: Vec<Value> = names
        .map(|name| json!({ "state": { "name": alike(name) } }))
        .collect();
    let types = once(wanted.categories.iter().map(|one| state_type(*one)));
    if !types.is_empty() {
        any.push(json!({ "state": { "type": { "in": types } } }));
    }
    (!any.is_empty()).then(|| json!({ "or": any }))
}

fn assignee_clause(assignee: Option<&str>) -> Value {
    let Some(typed) = assignee else {
        return json!({ "assignee": { "null": true } });
    };
    let typed = trim(typed);
    let typed = typed.strip_prefix('@').unwrap_or(typed);
    json!({ "assignee": { "or": [
        { "name": { "containsIgnoreCase": typed } },
        { "displayName": { "eqIgnoreCase": typed } },
        { "email": { "eqIgnoreCase": typed } },
    ] } })
}

/// A query as Linear's `IssueFilter` takes it, each narrowing a clause of an `and`: none narrows nothing. None where nothing
/// can be found: keys none of which is a Linear key, or a parent that isn't one.
pub fn filter_of(query: &IssueQuery) -> Option<Value> {
    let typed = query.keys.as_deref().unwrap_or_default();
    let keys: Vec<KeyParts> = typed.iter().filter_map(|key| key_parts_of(key)).collect();
    if !typed.is_empty() && keys.is_empty() {
        return None;
    }
    let parent = match &query.parent {
        None => None,
        Some(parent) => Some(key_parts_of(parent)?),
    };
    let mut all: Vec<Value> = Vec::new();
    if let Some(team) = &query.container {
        all.push(json!({ "team": { "id": { "eq": team } } }));
    }
    let over = ["completed", "canceled"];
    match query.state {
        IssueState::All => {}
        IssueState::Open => all.push(json!({ "state": { "type": { "nin": over } } })),
        IssueState::Closed => all.push(json!({ "state": { "type": { "in": over } } })),
    }
    if query.mine == Some(true) {
        all.push(json!({ "assignee": { "isMe": { "eq": true } } }));
    }
    // Every word, each in its title or its description.
    let words = query.text.as_deref().unwrap_or_default().split(is_space);
    all.extend(words.filter(|word| !word.is_empty()).map(|word| {
        json!({ "or": [
            { "title": { "containsIgnoreCase": word } },
            { "description": { "containsIgnoreCase": word } },
        ] })
    }));
    let labels = query.labels.iter().flatten();
    all.extend(labels.map(|label| json!({ "labels": { "some": { "name": alike(label) } } })));
    all.extend(status_clause(query));
    if let Some(project) = &query.project {
        all.push(json!({ "project": { "name": alike(project) } }));
    }
    if let Some(milestone) = &query.milestone {
        all.push(json!({ "projectMilestone": { "name": alike(milestone) } }));
    }
    if let Some(cycle) = &query.cycle {
        all.push(json!({ "cycle": cycle_clause(cycle) }));
    }
    if let Some(assignee) = &query.assignee {
        all.push(assignee_clause(assignee.as_deref()));
    }
    if let Some(levels) = query.priority.as_ref().filter(|levels| !levels.is_empty()) {
        let numbers = once(levels.iter().map(|level| priority_number(*level)));
        all.push(json!({ "priority": { "in": numbers } }));
    }
    if let Some(KeyParts { team, number }) = parent {
        let team = json!({ "key": { "eqIgnoreCase": team } });
        all.push(json!({ "parent": { "team": team, "number": { "eq": number } } }));
    }
    if let Some(since) = &query.updated_since {
        all.push(json!({ "updatedAt": { "gte": moment_of(since) } }));
    }
    if !keys.is_empty() {
        all.push(keys_clause(&keys));
    }
    Some(if all.is_empty() {
        json!({})
    } else {
        json!({ "and": all })
    })
}
