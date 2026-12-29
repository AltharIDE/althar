//! The note one step of an errand leaves in a thread (packages/runtime/src/connections/errands/errandNotes.ts): one short
//! line in words, its links as their labels, and the host's raw answer, where there is one, kept apart to be folded under
//! "Details". The person's own words are on the errand, not here.

use althar_kit::js::{is_space, length, patterns, slice_to, trim};
use althar_record::json::Json;
use serde::Serialize;
use serde_json::Value;

use super::labels::{NoteLink, add, label_of, link_prose, short_target, subject};
use super::step_words::{SaidStep, for_the_person, list, lower, small, step_words};

patterns! {
    SPACES = new(r"\s+");
}

/// How much of a raw answer is kept for the fold.
pub const DETAILS_MOST: usize = 4000;
/// The longest line a prose answer may be before the rest moves into the fold.
pub const TITLE_MOST: usize = 240;

/// A note as its thread shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StepNote {
    pub title: String,
    /// Each label in the title that is a link, with where it goes.
    pub links: Vec<NoteLink>,
    /// The raw answer, pretty-printed and cut: shown folded, never in the line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

pub(super) fn trimmed(text: &str, most: usize) -> String {
    let long = length(text);
    if long <= most {
        return text.to_owned();
    }
    let cut = slice_to(text, most);
    format!(
        "{}\n… ({} more characters cut)",
        cut.trim_end_matches(is_space),
        long - most
    )
}

/// The last space of a text at `most` units or before, counted in them; -1 where there is none.
pub(super) fn space_by(text: &str, most: usize) -> i64 {
    let mut last = -1;
    let mut at = 0;
    for character in text.chars() {
        if at > most {
            break;
        }
        if character == ' ' {
            last = i64::try_from(at).unwrap_or(-1);
        }
        at += character.len_utf16();
    }
    last
}

fn as_words(tool: &str) -> String {
    tool.replace('_', " ")
}

/// A host's answer as the tools keep it: its status and body as JSON. Anything else is prose.
struct Parsed {
    status: Option<Json>,
    shown: String,
    message: Option<String>,
}

fn parse(answer: &str) -> Option<Parsed> {
    let value = Json::parse(answer).ok()?;
    if !matches!(value, Json::List(_) | Json::Fields(_)) {
        return None;
    }
    let status = (value.get("status")).filter(|status| matches!(status, Json::Number(_)));
    let message = value.get("body").and_then(|body| {
        match body.get("message").or_else(|| body.get("error")) {
            Some(Json::Text(said)) => Some(said.clone()),
            _ => match body.get("errors") {
                Some(Json::List(errors)) => match errors.first() {
                    Some(Json::Text(said)) => Some(said.clone()),
                    Some(first) => first.text_of("message").map(str::to_owned),
                    None => None,
                },
                _ => None,
            },
        }
    });
    Some(Parsed {
        status: status.cloned(),
        shown: trimmed(&value.pretty(), DETAILS_MOST),
        message,
    })
}

fn strings(request: &Value, field: &str) -> Vec<String> {
    let given = request.get(field).and_then(Value::as_array);
    (given.into_iter().flatten())
        .filter_map(|one| one.as_str().map(str::to_owned))
        .collect()
}

/// The line a known tool gets, from what it was asked: none where the tool has no phrase of its own.
fn phrase(tool: &str, request: &Value, at: &str) -> Option<String> {
    Some(match tool {
        "request_pull_request_reviewers" => {
            let mut names = strings(request, "reviewers");
            names.extend(strings(request, "teams"));
            if names.is_empty() {
                format!("Asked for a review of {at}")
            } else {
                format!("Asked {} to review {at}", list(&names))
            }
        }
        "resolve_review_thread" => {
            if request.get("resolved") == Some(&Value::Bool(false)) {
                format!("Reopened a review thread on {at}")
            } else {
                format!("Resolved a review thread on {at}")
            }
        }
        "mark_pull_request_draft" => format!("Marked {at} as a draft"),
        "merge_pull_request" => format!("Merged {at}"),
        "post_review" => {
            let verdict = request.get("verdict").and_then(Value::as_str);
            let verdict = verdict.unwrap_or_default().to_lowercase();
            if verdict.contains("approve") {
                format!("Approved {at}")
            } else if verdict.contains("change") {
                format!("Asked for changes on {at}")
            } else {
                format!("Posted a review on {at}")
            }
        }
        "change_issue_relation" => format!("Changed a relation on {at}"),
        "upload_issue_attachment" => format!("Attached a file to {at}"),
        "edit_issue_comment" => format!("Edited a comment on {at}"),
        "reply_to_issue_comment" => format!("Replied to a comment on {at}"),
        _ => return None,
    })
}

/// One step's note. `answer` is what the tool gave back: a host's JSON, or a sentence Althar wrote (a merge in the queue,
/// a release step), which is the line as it is, cut where it is long.
pub fn step_note(tool: &str, target: &str, request: &Value, answer: &str) -> StepNote {
    let at = subject(target);
    let links: Vec<NoteLink> = label_of(at).into_iter().collect();
    let Some(parsed) = parse(answer) else {
        return prose_note(tool, at, links, answer);
    };
    let failed = (parsed.status.as_ref())
        .is_some_and(|status| matches!(status, Json::Number(status) if *status >= 400.0));
    let named = phrase(tool, request, &short_target(at));
    let status = (parsed.status.as_ref())
        .map_or_else(String::new, |status| format!(" (HTTP {})", status.text()));
    let plain = || format!("{}: {}", as_words(tool), short_target(at));
    let title = if failed {
        let what = named.map_or_else(plain, |named| {
            format!("Couldn’t do this: {}", small(&named))
        });
        let why = parsed.message.as_deref().unwrap_or("the host refused it");
        format!("{what} — failed: {why}{status}")
    } else {
        named.unwrap_or_else(|| format!("{} — done{status}", plain()))
    };
    StepNote {
        title,
        links,
        details: Some(parsed.shown),
    }
}

/// A step's note from a sentence.
fn prose_note(tool: &str, at: &str, mut links: Vec<NoteLink>, answer: &str) -> StepNote {
    let said = SPACES.replace_all(trim(answer), " ");
    if said.is_empty() {
        return StepNote {
            title: format!("{}: {}: done", as_words(tool), short_target(at)),
            links,
            details: None,
        };
    }
    let (prose, named) = link_prose(&said);
    for link in named {
        add(&mut links, link);
    }
    // Where it had addresses, the whole sentence is kept for the fold, addresses and all.
    let whole = (prose != said).then(|| trimmed(&said, DETAILS_MOST));
    if length(&prose) <= TITLE_MOST {
        return StepNote {
            title: prose,
            links,
            details: whole,
        };
    }
    let end = usize::try_from(space_by(&prose, TITLE_MOST))
        .ok()
        .filter(|cut| *cut > TITLE_MOST / 2)
        .unwrap_or(TITLE_MOST);
    let cut = slice_to(&prose, end);
    StepNote {
        title: format!("{}…", cut.trim_end_matches(is_space)),
        links,
        details: Some(whole.unwrap_or_else(|| trimmed(&said, DETAILS_MOST))),
    }
}

/// A step that did not go through.
#[derive(Clone, Copy)]
pub struct Failed<'a> {
    pub tool: &'a str,
    pub target: &'a str,
    pub request: &'a Value,
    pub message: &'a str,
    /// It isn't known to have happened or not.
    pub uncertain: bool,
    /// The errand's step, where it was one: its own words say what was tried.
    pub step: Option<&'a SaidStep>,
}

/// The note for a step that did not go through: what it was, and plainly why. A refusal the host or Althar made proves
/// nothing was done; anything else is not known to have happened or not, and says so.
pub fn failed_note(failed: Failed<'_>) -> StepNote {
    let at = subject(failed.target);
    let link = label_of(at);
    let what = failed.step.map_or_else(
        || {
            let named = phrase(failed.tool, failed.request, &short_target(at));
            let named =
                named.unwrap_or_else(|| format!("{} {}", as_words(failed.tool), short_target(at)));
            small(&named)
        },
        |step| lower(&step_words(step)),
    );
    let whole = SPACES.replace_all(trim(failed.message), " ");
    // What the host or Althar said to the agent (a tool, an order) stays out of the line, and folds under Details whole.
    let plain = for_the_person(&whole);
    let why = match (plain.as_str(), failed.uncertain) {
        ("", true) => "it is not known whether it happened",
        ("", false) => "it did not go through",
        (plain, _) => plain,
    };
    let line = if failed.uncertain {
        format!("Not sure this went through: {what} — {why}")
    } else {
        format!("Couldn’t do this: {what} — failed: {why}")
    };
    let line = if length(&line) > TITLE_MOST {
        let cut = slice_to(&line, TITLE_MOST - 1);
        format!("{}…", cut.trim_end_matches(is_space))
    } else {
        line
    };
    let (title, named) = link_prose(&line);
    let mut links: Vec<NoteLink> = link.into_iter().collect();
    for link in named {
        add(&mut links, link);
    }
    StepNote {
        title,
        links,
        details: (plain != whole).then(|| trimmed(&whole, DETAILS_MOST)),
    }
}
