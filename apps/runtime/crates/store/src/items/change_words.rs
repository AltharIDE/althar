//! Changes to issues in words (packages/runtime/src/store/threads/issueChangeWords.ts): what an agent hears of a card, and
//! what a thread's transcript says of it: "status to Done", "labels +bug −docs", "a comment".
//!
//! A change is read as its record keeps it, JSON of the contract's: one that doesn't read says nothing.

use althar_record::json::Json;

/// A line of a change, as its card has it: a field set, or labels and people put on and taken off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    To {
        field: &'static str,
        to: Option<String>,
    },
    Among {
        field: &'static str,
        add: Vec<String>,
        remove: Vec<String>,
    },
}

impl Line {
    /// What of the issue it changes.
    pub fn field(&self) -> &'static str {
        match self {
            Self::To { field, .. } | Self::Among { field, .. } => field,
        }
    }
}

/// The fields a line may set.
const FIELDS: [&str; 16] = [
    "status",
    "close",
    "priority",
    "assignee",
    "project",
    "milestone",
    "cycle",
    "parent",
    "estimate",
    "type",
    "components",
    "due",
    "title",
    "description",
    "comment",
    "link",
];

impl From<&Line> for Json {
    fn from(line: &Line) -> Self {
        match line {
            Line::To { field, to } => {
                althar_record::fields! { "field" => *field, "to" => to.as_deref() }
            }
            Line::Among { field, add, remove } => {
                althar_record::fields! { "field" => *field, "add" => add.clone(), "remove" => remove.clone() }
            }
        }
    }
}

/// A line of a change in words (`lineWords`).
pub fn line_words(line: &Line) -> String {
    let (field, to) = match line {
        Line::Among { field, add, remove } => {
            let add = add.iter().map(|one| format!("+{one}"));
            let all = add.chain(remove.iter().map(|one| format!("−{one}")));
            return format!("{field} {}", all.collect::<Vec<_>>().join(" "));
        }
        Line::To { field, to } => (*field, to.as_deref()),
    };
    match (field, to) {
        ("close", _) => "closed".to_owned(),
        ("description", _) => "its description rewritten".to_owned(),
        ("comment", _) => "a comment".to_owned(),
        ("link", to) => format!("a link to {}", to.unwrap_or_default()),
        ("assignee", None) => "unassigned".to_owned(),
        ("assignee", Some(to)) => format!("assigned to {to}"),
        ("project" | "milestone" | "cycle", None) => format!("out of its {field}"),
        ("parent", None) => "out of its parent".to_owned(),
        ("parent", Some(to)) => format!("part of {to}"),
        ("estimate", None) => "no estimate".to_owned(),
        ("due", None) => "no due date".to_owned(),
        ("due", Some(to)) => format!("due {to}"),
        (field, to) => format!("{field} to {}", to.unwrap_or_default()),
    }
}

fn said(lines: &[Line]) -> String {
    lines.iter().map(line_words).collect::<Vec<_>>().join(", ")
}

fn line_of(kept: &Json) -> Option<Line> {
    let field = kept.text_of("field")?;
    if let Some(field) = FIELDS.into_iter().find(|known| *known == field) {
        let to = match kept.get("to")? {
            Json::Null => None,
            Json::Text(to) => Some(to.clone()),
            _ => return None,
        };
        return Some(Line::To { field, to });
    }
    let field = ["labels", "assignees"]
        .into_iter()
        .find(|known| *known == field)?;
    let texts = |name| match kept.get(name)? {
        Json::List(all) => {
            let text = |one: &Json| match one {
                Json::Text(text) => Some(text.clone()),
                _ => None,
            };
            all.iter().map(text).collect::<Option<Vec<_>>>()
        }
        _ => None,
    };
    let (add, remove) = (texts("add")?, texts("remove")?);
    Some(Line::Among { field, add, remove })
}

/// A card's lines for an issue, as its item keeps them, in words; nothing for what doesn't read as lines
/// (`changeLinesWords`).
pub fn kept_lines_words(lines: Option<&Json>) -> String {
    let Some(Json::List(lines)) = lines else {
        return String::new();
    };
    let lines: Option<Vec<Line>> = lines.iter().map(line_of).collect();
    lines.map_or_else(String::new, |lines| said(&lines))
}

/// A priority as trackers show it.
fn priority_words(priority: &str) -> &str {
    match priority {
        "urgent" => "Urgent",
        "high" => "High",
        "medium" => "Medium",
        "low" => "Low",
        "none" => "No priority",
        other => other,
    }
}

/// What an issue's entry on a card holds that its lines say: its change, and its comment or link.
#[derive(Clone, Copy, Debug)]
pub struct Entry<'a> {
    pub key: &'a str,
    pub change: &'a Json,
    pub comment: Option<&'a str>,
    /// Where its link leads.
    pub link: Option<&'a str>,
    /// Its tracker gives an issue one assignee, rather than several: how people put on it read.
    pub one_assignee: bool,
}

impl<'a> Entry<'a> {
    /// One as a card keeps it.
    pub fn of(kept: &'a Json) -> Self {
        Self {
            key: kept.text_of("key").unwrap_or_default(),
            change: kept.get("change").unwrap_or(&Json::Null),
            comment: kept.text_of("comment"),
            link: kept.get("link").and_then(|link| link.text_of("url")),
            one_assignee: kept.text_of("assignees") == Some("one"),
        }
    }
}

/// The names of what is put on or taken off.
fn names(among: &Json, side: &str) -> Vec<String> {
    match among.get(side) {
        Some(Json::List(all)) => {
            let names = all.iter().filter_map(|one| one.text_of("name"));
            names.map(str::to_owned).collect()
        }
        _ => Vec::new(),
    }
}

/// Who a change assigns, in a line: on a tracker with one assignee, the one it is assigned to, or unassigned; on one with
/// several, those put on and taken off; everyone taken off, unassigned.
fn assignee_line(change: &Json, one: bool) -> Line {
    let field = "assignee";
    match change {
        Json::Null => Line::To { field, to: None },
        change if one => Line::To {
            field,
            to: names(change, "add").pop(),
        },
        change => Line::Among {
            field: "assignees",
            add: names(change, "add"),
            remove: names(change, "remove"),
        },
    }
}

/// What one issue's change says, in a line each: the card's, and what agents hear (`linesOf`).
pub fn lines_of(entry: &Entry<'_>) -> Vec<Line> {
    let wanted = |field: &str| entry.change.get(field);
    let mut lines = Vec::new();
    let mut to = |field: &'static str, to: Option<String>| lines.push(Line::To { field, to });
    let owned = |text: &str| Some(text.to_owned());
    let named = |of: &Json, name: &str| of.text_of(name).map(str::to_owned);
    if let Some(status) = wanted("status") {
        to("status", named(status, "name"));
    }
    if wanted("close") == Some(&Json::Bool(true)) {
        to("close", None);
    }
    if let Some(Json::Text(priority)) = wanted("priority") {
        to("priority", owned(priority_words(priority)));
    }
    if let Some(assignee) = wanted("assignee") {
        lines.push(assignee_line(assignee, entry.one_assignee));
    }
    if let Some(labels) = wanted("labels") {
        lines.push(Line::Among {
            field: "labels",
            add: names(labels, "add"),
            remove: names(labels, "remove"),
        });
    }
    let mut to = |field: &'static str, to: Option<String>| lines.push(Line::To { field, to });
    for field in ["project", "milestone", "cycle"] {
        if let Some(wanted) = wanted(field) {
            to(field, named(wanted, "name"));
        }
    }
    if let Some(parent) = wanted("parent") {
        to("parent", named(parent, "key"));
    }
    match wanted("estimate") {
        Some(Json::Null) => to("estimate", None),
        Some(estimate) => to("estimate", Some(estimate.text())),
        None => {}
    }
    if let Some(kind) = wanted("type") {
        to("type", named(kind, "name"));
    }
    if let Some(Json::List(components)) = wanted("components") {
        let names = components.iter().filter_map(|one| one.text_of("name"));
        to("components", Some(names.collect::<Vec<_>>().join(", ")));
    }
    for field in ["due", "title", "description"] {
        match wanted(field) {
            Some(Json::Text(text)) => to(field, owned(text)),
            Some(_) => to(field, None),
            None => {}
        }
    }
    if let Some(comment) = entry.comment {
        to("comment", owned(comment));
    }
    if let Some(link) = entry.link {
        to("link", owned(link));
    }
    lines
}

/// What a card changes, in words: "DEV-67: status to Done; DEV-142: priority to Low".
pub fn change_words(entries: &[Entry<'_>]) -> String {
    let entry = |entry: &Entry<'_>| format!("{}: {}", entry.key, said(&lines_of(entry)));
    entries.iter().map(entry).collect::<Vec<_>>().join("; ")
}
