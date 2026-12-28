//! An errand's step and what it waits for, in words the person reads (packages/runtime/src/connections/errands/
//! errandNotes.ts, as far as a card says them).

use althar_kit::js::{patterns, trim};
use serde_json::Value;

use crate::json::text_or_none;

patterns! {
    ADDRESS = new(r"^https?:\/\/\S+");
    PULL = new(r"\/(?:pull|issues|pull-requests)\/(\d+)");
    REQUEST = new(r"\/merge_requests\/(\d+)");
    RELEASE = new(r"\/releases\/tag\/([^/?#\s]+)");
    KEY = new(r"\/(?:issue|browse)\/([A-Z][A-Z0-9]*-\d+)");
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

/// A step an errand keeps: its tool and what it acts on.
#[derive(Clone, Copy)]
pub struct Step<'a> {
    pub tool: &'a str,
    pub target: &'a str,
    /// The step in a few plain words, as the agent that kept it put it.
    pub says: Option<&'a str>,
    /// The tool's arguments, where they name what it acts on.
    pub request: &'a Value,
}

/// Percent-escapes read, as `decodeURIComponent` does; a text that doesn't read, as it is.
fn decoded(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [byte, after @ ..] = rest {
        rest = after;
        if *byte != b'%' {
            bytes.push(*byte);
            continue;
        }
        let read = (after.get(..2))
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        let Some(read) = read else {
            return text.to_owned();
        };
        bytes.push(read);
        rest = after.get(2..).unwrap_or_default();
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_owned())
}

/// A change, issue or release as people say it: #698, !12, DEV-145. None where the address doesn't say.
fn label_of(target: &str) -> Option<String> {
    let [url] = ADDRESS.exec::<1>(target)?;
    let url = url?;
    let of =
        |found: Option<[Option<&str>; 2]>| found.and_then(|[_, group]| group.map(str::to_owned));
    (of(PULL.exec(url)).map(|number| format!("#{number}")))
        .or_else(|| of(REQUEST.exec(url)).map(|number| format!("!{number}")))
        .or_else(|| of(RELEASE.exec(url)).map(|tag| decoded(&tag)))
        .or_else(|| of(KEY.exec(url)))
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(|first| first.to_uppercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

/// Lower-cased to go mid-sentence, unless it starts with a name or an acronym (PR, GitHub).
fn lower(text: &str) -> String {
    if !STARTS_A_SENTENCE.test(text) || STARTS_A_NAME.test(text) {
        return text.to_owned();
    }
    let mut chars = text.chars();
    let first = chars.next().map(|first| first.to_lowercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

fn unstop(text: &str) -> String {
    STOP.without_first(trim(text))
}

/// A tag as a release names it, v0.9.0 or 0.9.0, from the tool's arguments or the end of its target.
fn tag_of(step: &Step<'_>) -> Option<String> {
    let asked = text_or_none(step.request, "tag")
        .map(trim)
        .unwrap_or_default();
    if !asked.is_empty() {
        return Some(asked.to_owned());
    }
    let [_, tag] = TAG.exec::<2>(trim(step.target))?;
    tag.map(str::to_owned)
}

/// The target as a line names it: the part before " thread …" or " comment …".
fn subject(target: &str) -> &str {
    let ends = [" thread ", " comment "]
        .into_iter()
        .filter_map(|word| target.find(word));
    ends.min().map_or(target, |at| &target[..at])
}

/// A step's words: the agent's own; else what a known tool does to the thing its target names as people do (#958, v0.9.0,
/// DEV-12); else the tool alone.
pub fn step_words(step: &Step<'_>) -> String {
    let said = unstop(step.says.unwrap_or_default());
    if !said.is_empty() {
        return capital(&said);
    }
    let label = label_of(subject(step.target));
    match step.tool {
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
fn known_clause(wait: &Value) -> Option<String> {
    let said = unstop(text_or_none(wait, "says").unwrap_or_default());
    if !said.is_empty() {
        return Some(lower(&ONCE.without_first(&said)));
    }
    let kind = text_or_none(wait, "kind")
        .unwrap_or_default()
        .to_lowercase();
    let kind = BETWEEN.replace_all(&kind, "_");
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

fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first, second, _, _, ..] => {
            format!("{first}, {second} and {} more", names.len() - 2)
        }
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

/// What a step waits for, as "once it’s open and its checks pass", of the waits Althar has words for; empty where it
/// waits on nothing such.
pub fn waits_words(waits: &[Value]) -> String {
    let mut clauses: Vec<String> = Vec::new();
    for clause in waits.iter().filter_map(known_clause) {
        if !clause.is_empty() && !clauses.contains(&clause) {
            clauses.push(clause);
        }
    }
    if clauses.is_empty() {
        return String::new();
    }
    format!("once {}", list(&clauses))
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

/// A reason as written to the person, to follow a dash: what it says of them, to them; what it says to the agent (tools,
/// orders) left out.
pub fn plain_reason(reason: &str) -> String {
    let flat = SPACES.replace_all(trim(reason), " ");
    let said: Vec<String> = (sentences(&flat).into_iter().map(trim))
        .map(|sentence| {
            // That there was an objection is the person's to know.
            if OBJECTION.test(sentence) && for_the_agent(sentence) {
                "There was a new objection."
            } else {
                sentence
            }
        })
        .filter(|sentence| !sentence.is_empty() && !for_the_agent(sentence))
        .map(|sentence| THE_PERSON.replace_all(&THE_PERSONS.replace_all(sentence, "your"), "you"))
        .collect();
    lower(&unstop(&said.join(" ")))
}
