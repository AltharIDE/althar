//! A search for issues as Jira's own query language asks it.

use althar_kit::js::{slice_to, trim};

use super::priorities::level_of;
use crate::dates::{date_parse, iso};
use crate::model::{IssueQuery, IssueState, Priority, StatusCategory, alike};

althar_kit::js::patterns! {
    /// A key as Jira writes it: PROJ-123.
    KEY = new(r"^[A-Z][A-Z0-9_]*-\d+$");
    DAY = new(r"^\d{4}-\d{2}-\d{2}$");
}

/// A JQL string, quoted.
pub(super) fn quoted(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// A key as Jira writes it, upper-cased, typed in any case. Anything else is no Jira issue's.
pub(super) fn jira_key_of(typed: &str) -> Option<String> {
    let key = trim(typed).to_uppercase();
    KEY.test(&key).then_some(key)
}

/// The Jira keys among those a query names.
pub(super) fn keys_of(query: &IssueQuery) -> Vec<String> {
    let keys = query.keys.iter().flatten();
    keys.filter_map(|key| jira_key_of(key)).collect()
}

/// Whether a query asks for keys, and none of them is Jira's.
pub(super) fn none_is_jiras(query: &IssueQuery) -> bool {
    query.keys.as_ref().is_some_and(|keys| !keys.is_empty()) && keys_of(query).is_empty()
}

/// The status category each category is in, by Jira's name: it has no other three, so a backlog is To Do, and cancelled Done.
fn jiras_category(category: StatusCategory) -> &'static str {
    match category {
        StatusCategory::Triage | StatusCategory::Backlog | StatusCategory::Todo => "To Do",
        StatusCategory::Started => "In Progress",
        StatusCategory::Done | StatusCategory::Cancelled => "Done",
    }
}

/// Each once, where it first came.
pub(super) fn distinct<T: PartialEq>(all: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut each = Vec::new();
    for one in all {
        if !each.contains(&one) {
            each.push(one);
        }
    }
    each
}

/// A list of names, quoted, for `in`.
fn list_of<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let names = distinct(names).into_iter().map(quoted);
    format!("({})", names.collect::<Vec<_>>().join(", "))
}

/// Clauses either of which will do.
fn either(clauses: Vec<String>) -> Option<String> {
    match clauses.as_slice() {
        [] => None,
        [one] => Some(one.clone()),
        several => Some(format!("({})", several.join(" OR "))),
    }
}

/// A moment or a day as JQL compares them, in UTC: a day as it is, a moment to its minute. One that doesn't read goes as typed.
fn jql_time_of(since: &str) -> String {
    let typed = trim(since);
    if DAY.test(typed) {
        return typed.to_owned();
    }
    match date_parse(typed).and_then(iso) {
        Some(at) => slice_to(&at, 16).replacen('T', " ", 1),
        None => typed.to_owned(),
    }
}

/// What a query's JQL needs found first: the people its assignee was found to be, by id; the site's priorities, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The people.
    pub people: Vec<String>,
    /// The priorities.
    pub priorities: Vec<String>,
}

/// A search's JQL, as a query narrows it, each filter a clause, newest change first. Cloud refuses a search that narrows
/// nothing, so one that doesn't asks for every issue in a project. None where nothing can be found: keys none of which is a Jira
/// key, an assignee found to be nobody, levels of priority the site has none of.
pub fn jql_for(query: &IssueQuery, found: &Found) -> Option<String> {
    let someone = matches!(query.assignee, Some(Some(_)));
    if none_is_jiras(query) || (someone && found.people.is_empty()) {
        return None;
    }
    let parent = match &query.parent {
        None => None,
        Some(parent) => Some(jira_key_of(parent)?),
    };
    let levels = query.priority.as_deref().unwrap_or_default();
    let priorities = found.priorities.iter().map(String::as_str);
    let priorities: Vec<&str> = priorities
        .filter(|name| levels.contains(&level_of(name)))
        .collect();
    let mut priority = Vec::new();
    if !priorities.is_empty() {
        priority.push(format!("priority in {}", list_of(priorities)));
    }
    if levels.contains(&Priority::None) {
        priority.push("priority is EMPTY".to_owned());
    }
    if !levels.is_empty() && priority.is_empty() {
        return None;
    }

    let mut clauses = Vec::new();
    let mut narrow = |clause: Option<String>| clauses.extend(clause);
    let container = query.container.as_ref();
    narrow(container.map(|project| format!("project = {}", quoted(project))));
    narrow(match query.state {
        IssueState::Open => Some("statusCategory != Done".to_owned()),
        IssueState::Closed => Some("statusCategory = Done".to_owned()),
        IssueState::All => None,
    });
    narrow((query.mine == Some(true)).then(|| "assignee = currentUser()".to_owned()));
    let text = query
        .text
        .as_deref()
        .map(trim)
        .filter(|text| !text.is_empty());
    narrow(text.map(|text| format!("text ~ {}", quoted(text))));
    for label in query.labels.iter().flatten() {
        narrow(Some(format!("labels = {}", quoted(trim(label)))));
    }
    if let Some(status) = &query.status {
        let (names, categories) = (&status.names, &status.categories);
        let mut any = Vec::new();
        if !names.is_empty() {
            let names = list_of(names.iter().map(|name| trim(name)));
            any.push(format!("status in {names}"));
        }
        if !categories.is_empty() {
            let categories = list_of(categories.iter().copied().map(jiras_category));
            any.push(format!("statusCategory in {categories}"));
        }
        narrow(either(any));
    }
    let milestone = query.milestone.as_deref().map(trim);
    narrow(milestone.map(|version| format!("fixVersion = {}", quoted(version))));
    narrow(query.cycle.as_deref().map(|cycle| {
        if alike(cycle, "current") {
            return "sprint in openSprints()".to_owned();
        }
        format!("sprint = {}", quoted(trim(cycle)))
    }));
    narrow(query.assignee.as_ref().map(|assignee| match assignee {
        None => "assignee is EMPTY".to_owned(),
        Some(_) => {
            let people = list_of(found.people.iter().map(String::as_str));
            format!("assignee in {people}")
        }
    }));
    narrow(either(priority));
    narrow(parent.map(|parent| format!("parent = {parent}")));
    let since = query.updated_since.as_deref().map(jql_time_of);
    narrow(since.map(|since| format!("updated >= {}", quoted(&since))));
    let keys = distinct(keys_of(query)).join(", ");
    narrow((!keys.is_empty()).then(|| format!("key in ({keys})")));
    let narrowed = if clauses.is_empty() {
        "project IS NOT EMPTY".to_owned()
    } else {
        clauses.join(" AND ")
    };
    Some(format!("{narrowed} ORDER BY updated DESC"))
}
