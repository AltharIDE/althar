//! An errand's step and what it waits for, in words the person reads (packages/runtime/src/connections/errands/
//! errandNotes.ts): the agent's own where it left some, else Althar's.

use althar_kit::js::{patterns, trim};
use serde::Deserialize;
use serde_json::Value;

use super::labels::{label_of, subject};

patterns! {
    STARTS_A_SENTENCE = new(r"^[A-Z][a-z]");
    STARTS_A_NAME = new(r"^[A-Z][a-z]+[A-Z]");
    STOP = new(r"[.\s]+$");
    TAG = new(r"(?:^|\s)(v?\d+(?:\.\d+)+(?:[-+][\w.]+)?)$");
    SERVER = new(r"^mcp__[^_]+__");
    ONCE = any_case(r"^(?:once|when|after|until)\s+");
    BETWEEN = new(r"[-\s]+");
    REVIEWED = new(r"review|approv");
    TURN = new(r"merge_(?:queue|train|line|in_flight)");
    PUBLISHED = new(r"release|publish");
    SPACES = new(r"\s+");
    A_TOOL = new(r"\b[a-z]+_[a-z_]+\b");
    AN_ORDER = any_case(r"^\s*(?:read|use|say|keep|ask|try|tell|resume|call|name)\b");
    THEIR_WORD = any_case(r"(?:waits? for|on|needs?) the person’s (?:fresh )?(?:word|message)|word again");
    OBJECTION = any_case(r"\bobjection\b");
    THE_PERSONS = any_case(r"\bthe person’s\b");
    THE_PERSON = any_case(r"\bthe person\b");
}

/// What a step waits for: its kind, and the agent's own words for it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Wait {
    pub kind: String,
    #[serde(default)]
    pub says: Option<String>,
}

/// A step as the person reads it: what it does, and what it waits for, in Althar's words where the agent left none.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SaidStep {
    pub tool: String,
    pub target: String,
    /// The step in a few plain words, as the agent that kept it put it: "Merge the 0.9.0 pull request".
    #[serde(default)]
    pub says: Option<String>,
    /// The tool's arguments, where they name what it acts on (a tag).
    #[serde(default)]
    pub request: Value,
    #[serde(default)]
    pub waits: Vec<Wait>,
}

/// A text with its first character changed as `to` says.
fn with_first(text: &str, to: impl Fn(char) -> String) -> String {
    let mut chars = text.chars();
    chars.next().map(to).unwrap_or_default() + chars.as_str()
}

pub(super) fn capital(text: &str) -> String {
    with_first(text, |first| first.to_uppercase().to_string())
}

pub(super) fn small(text: &str) -> String {
    with_first(text, |first| first.to_lowercase().to_string())
}

/// Lower-cased to go mid-sentence, unless it starts with a name or an acronym (PR, GitHub).
pub(super) fn lower(text: &str) -> String {
    if STARTS_A_SENTENCE.test(text) && !STARTS_A_NAME.test(text) {
        small(text)
    } else {
        text.to_owned()
    }
}

pub(super) fn unstop(text: &str) -> String {
    STOP.without_first(trim(text))
}

/// A tag as a release names it, v0.9.0 or 0.9.0, from the tool's arguments or the end of its target.
fn tag_of(step: &SaidStep) -> Option<String> {
    let asked = step.request.get("tag").and_then(Value::as_str).map(trim);
    if let Some(asked) = asked.filter(|asked| !asked.is_empty()) {
        return Some(asked.to_owned());
    }
    let [_, tag] = TAG.exec::<2>(trim(&step.target))?;
    tag.map(str::to_owned)
}

/// A step's words: the agent's own; else what a known tool does to the thing its target names as people do (#958, v0.9.0,
/// DEV-12); else the tool alone. A target with no such name (a branch, owner/repo, task:<slug>) is never said: it means
/// nothing to the person.
pub fn step_words(step: &SaidStep) -> String {
    let said = unstop(step.says.as_deref().unwrap_or_default());
    if !said.is_empty() {
        return capital(&said);
    }
    let label = label_of(subject(&step.target)).map(|link| link.label);
    match step.tool.as_str() {
        "merge_pull_request" => match label {
            None => "Merge the pull request".to_owned(),
            Some(label) => format!("Merge {label}"),
        },
        "push_tag" => match tag_of(step) {
            None => "Push the tag".to_owned(),
            Some(tag) => format!("Tag {tag}"),
        },
        "publish_release" => match label.or_else(|| tag_of(step)) {
            None => "Publish the release".to_owned(),
            Some(tag) => format!("Publish the {tag} release"),
        },
        "approve_release_run" => match tag_of(step) {
            None => "Approve the release run".to_owned(),
            Some(tag) => format!("Approve the {tag} release run"),
        },
        tool => {
            let tool = SERVER.without_first(tool).replace('_', " ");
            let tool = trim(&tool);
            capital(&label.map_or_else(|| tool.to_owned(), |label| format!("{tool} {label}")))
        }
    }
}

/// A wait's clause, to follow "once": the agent's words, else the kind Althar knows; none where it is neither.
fn known_clause(wait: &Wait) -> Option<String> {
    let said = unstop(wait.says.as_deref().unwrap_or_default());
    if !said.is_empty() {
        return Some(lower(&ONCE.without_first(&said)));
    }
    let kind = BETWEEN.replace_all(&wait.kind.to_lowercase(), "_");
    let clause = match kind.as_str() {
        "task_pull_request" => "its pull request is ready",
        "review_settled" => "its review is settled",
        "lead_done" => "its lead finishes",
        "post_merge" => "the checks after the merge pass",
        "run" => "its run asks for approval",
        "draft" => "its draft is ready",
        kind if kind.contains("check") => "its checks pass",
        kind if REVIEWED.test(kind) => "it’s approved",
        kind if TURN.test(kind) => "its turn to merge comes",
        kind if kind.contains("merged") => "it’s merged",
        kind if kind.contains("open") => "it’s open",
        kind if PUBLISHED.test(kind) => "it’s published",
        _ => return None,
    };
    Some(clause.to_owned())
}

/// Whether a wait has words for the person: its agent's, or Althar's for its kind.
pub fn known_wait(wait: &Wait) -> bool {
    known_clause(wait).is_some()
}

/// Names as a list, the third on counted where they are more than three.
pub(super) fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first, second, _, _, ..] => format!("{first}, {second} and {} more", names.len() - 2),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

fn once_each(clauses: impl Iterator<Item = String>) -> Vec<String> {
    let mut each: Vec<String> = Vec::new();
    for clause in clauses {
        if !each.contains(&clause) {
            each.push(clause);
        }
    }
    each
}

/// What a step waits for, as "once it’s open and its checks pass", a kind Althar has no words for made plain; empty where
/// it waits on nothing.
pub fn waits_words(step: &SaidStep) -> String {
    let clause = |wait: &Wait| {
        known_clause(wait).unwrap_or_else(|| trim(&wait.kind.replace('_', " ")).to_owned())
    };
    let clauses = once_each(
        step.waits
            .iter()
            .map(clause)
            .filter(|clause| !clause.is_empty()),
    );
    if clauses.is_empty() {
        String::new()
    } else {
        format!("once {}", list(&clauses))
    }
}

/// What an unwatched wait means to the person: why Althar cannot go on, and how to get it going.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plain {
    pub why: String,
    pub can: Option<String>,
}

/// What the waits Althar can't watch, of `watched` kinds it can, mean to the person; none where it watches them all.
pub fn unwatched(steps: &[SaidStep], watched: &[&str]) -> Option<Plain> {
    let waits: Vec<&Wait> = (steps.iter().flat_map(|step| &step.waits))
        .filter(|wait| !watched.contains(&wait.kind.as_str()))
        .collect();
    if waits.is_empty() {
        return None;
    }
    let clauses = once_each(waits.into_iter().filter_map(known_clause));
    Some(Plain {
        why: if clauses.is_empty() {
            "Althar can’t tell what it waits for".to_owned()
        } else {
            format!("Althar can’t tell when {}", list(&clauses))
        },
        can: Some("Ask for it again to keep it another way.".to_owned()),
    })
}

/// Sentences that speak to the agent, not the person: a tool's name, an order, or where the errand waits for the
/// person's word.
fn for_the_agent(sentence: &str) -> bool {
    A_TOOL.test(sentence) || AN_ORDER.test(sentence) || THEIR_WORD.test(sentence)
}

/// A text's sentences (`/[^.!?]+(?:[.!?]+(?=\s|$)|$)/g`): each up to stops with a space or the end after them. What
/// stands before a stop inside a word is in none.
fn sentences(text: &str) -> Vec<&str> {
    let is_stop = |c: char| matches!(c, '.' | '!' | '?');
    let mut found = Vec::new();
    let mut rest = text.trim_start_matches(is_stop);
    while !rest.is_empty() {
        let words = rest.find(is_stop).unwrap_or(rest.len());
        let after = rest[words..].trim_start_matches(is_stop);
        let end = rest.len() - after.len();
        if after.chars().next().is_none_or(althar_kit::js::is_space) {
            found.push(&rest[..end]);
        }
        rest = after;
    }
    found
}

/// A reason as written to the person: what it says of them, to them; what it says to the agent (tools, orders) left out.
pub(super) fn for_the_person(reason: &str) -> String {
    let flat = SPACES.replace_all(trim(reason), " ");
    let said: Vec<String> = (sentences(&flat).into_iter().map(trim))
        .map(|sentence| {
            // "A new objection needs the person’s word again" is for the agent, but that there was an objection is the
            // person's to know.
            if OBJECTION.test(sentence) && for_the_agent(sentence) {
                "There was a new objection."
            } else {
                sentence
            }
        })
        .filter(|sentence| !sentence.is_empty() && !for_the_agent(sentence))
        .map(|sentence| THE_PERSON.replace_all(&THE_PERSONS.replace_all(sentence, "your"), "you"))
        .collect();
    said.join(" ")
}

/// That reason to follow a dash: lower-cased where it starts a sentence, without its stop.
pub fn plain_reason(reason: Option<&str>) -> String {
    lower(&unstop(&for_the_person(reason.unwrap_or_default())))
}
