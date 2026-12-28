//! A project's automations as an agent reads them, each in a line (`listAutomations`,
//! packages/runtime/src/coordinator/coordinator.ts), with when it runs in the contract's words (`scheduleInLine`,
//! packages/contracts/src/automations/schedules.ts, and its words in packages/words/src/en/errors/work.ts).

use althar_kit::js::trim;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};
use serde_json::Value;

use super::{failed, reading};
use crate::{Queries, automations};

/// `list_automations`.
pub(super) async fn list(queries: Queries, call: Call) -> Result<Answer, Failure> {
    let project = call.access.project_id;
    let found = reading(&queries, move |connection, reading| {
        automations::list(connection, reading, &project)
    });
    let all = found.await.map_err(|error| failed(&error))?.automations;
    if all.is_empty() {
        return Ok(Answer::Text("The project has no automations.".to_owned()));
    }
    let mut lines = vec!["The project’s automations, on this computer:".to_owned()];
    // As the wire has them: their words are read by their names there.
    let all = all.iter().filter_map(|one| serde_json::to_value(one).ok());
    lines.extend(all.map(|one| line(&one)));
    Ok(Answer::Text(lines.join("\n")))
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn line(one: &Value) -> String {
    let schedule = &one["schedule"];
    let every = text(schedule, "every");
    let timed = matches!(every, "week" | "hour");
    let stands = match (text(one, "state"), one["nextAt"].as_str()) {
        ("on", Some(next)) => format!("on, next at {next}"),
        ("on", None) if timed => "on".to_owned(),
        ("on", None) => "on, looking every few minutes".to_owned(),
        ("paused", _) if one["pausedBy"] == "itself" => {
            format!("paused itself: {}", text(one, "pauseReason"))
        }
        ("paused", _) => "paused by the person".to_owned(),
        _ => "waiting for the person to turn it on".to_owned(),
    };
    let work = if one["work"] != "review" {
        "a task from its prompt".to_owned()
    } else if timed || every == "pullRequestOpened" {
        let which = if one["reviewRequested"] == true {
            "reviews only pull requests asking for your review"
        } else {
            "a review of each new pull request"
        };
        let again = if one["newPushes"] == true {
            ", again once new commits are pushed"
        } else {
            ""
        };
        format!("{which}{again}")
    } else {
        "a review of the pull request it happened to".to_owned()
    };
    let last = one["latest"].get(0).map_or(String::new(), |last| {
        let why = (last["reason"].as_str()).map_or(String::new(), |why| format!(": {why}"));
        format!("; last run {}{why}", text(last, "state"))
    });
    format!(
        "- “{}” ({}): {}, {work}; {stands}{last}",
        text(one, "name"),
        text(one, "id"),
        in_line(&said(schedule))
    )
}

/// A schedule's words inside a sentence.
fn in_line(said: &str) -> String {
    let mut letters = said.chars();
    let first = letters.next().map(|first| first.to_ascii_lowercase());
    first.into_iter().chain(letters).collect()
}

/// Names as a sentence joins them: a, b and c.
fn joined(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

/// When a schedule runs (`scheduleWords`).
fn said(schedule: &Value) -> String {
    match text(schedule, "every") {
        "week" => at_a_time(schedule),
        "hour" => match schedule["minute"].as_f64() {
            None | Some(0.0) => "Every hour".to_owned(),
            Some(minute) => format!("Every hour at :{minute:02}"),
        },
        event => {
            let on = on(event, schedule);
            let only: Vec<String> = (schedule["only"].as_array().into_iter().flatten())
                .map(filter)
                .collect();
            if only.is_empty() {
                on
            } else {
                format!("{on}, if {}", joined(&only))
            }
        }
    }
}

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

fn at_a_time(schedule: &Value) -> String {
    let at = text(schedule, "at");
    let named = schedule["days"].as_array();
    let is_named = |day: usize| {
        (named.into_iter().flatten()).any(|named| named.as_f64() == Some((day + 1) as f64))
    };
    let days: Vec<usize> = (0..DAYS.len()).filter(|day| is_named(*day)).collect();
    let when = match days.as_slice() {
        // Every day in the small hours is every night.
        [_, _, _, _, _, _, _] if at < "06:00" => "Every night".to_owned(),
        [_, _, _, _, _, _, _] => "Every day".to_owned(),
        [0, 1, 2, 3, 4] => "Every weekday".to_owned(),
        [5, 6] => "Every weekend".to_owned(),
        days => {
            let names: Vec<String> = days.iter().map(|day| DAYS[*day].to_owned()).collect();
            format!("Every {}", joined(&names))
        }
    };
    format!("{when} at {}", at.strip_prefix('0').unwrap_or(at))
}

fn on(event: &str, schedule: &Value) -> String {
    let said = match event {
        "pullRequestOpened" => "When a pull request opens",
        "reviewRequested" => "When someone asks for my review",
        "pullRequestPushed" => "When a pull request gets new commits",
        "checksFailed" => "When a pull request’s checks fail",
        "pullRequestConflicted" => "When a pull request has conflicts",
        "pullRequestApproved" => "When a pull request is approved",
        "changesRequested" => "When a reviewer asks for changes",
        "pullRequestCommented" => "When someone comments on a pull request",
        "mentioned" => "When someone mentions me",
        "pullRequestMerged" => "When a pull request merges",
        "pullRequestClosed" => "When a pull request closes unmerged",
        "branchPushed" => "When the default branch gets new commits",
        "branchChecksFailed" => "When the default branch’s checks fail",
        "issueOpened" => "When an issue opens",
        "issueAssigned" => "When an issue is assigned to me",
        _ => {
            let label = trim(text(schedule, "label"));
            return match text(schedule, "match") {
                "contains" => format!("When an issue gets a label that contains “{label}”"),
                "matches" => format!("When an issue gets a label that matches /{label}/"),
                _ => format!("When an issue is labelled “{label}”"),
            };
        }
    };
    said.to_owned()
}

/// What narrows an event: its title contains “fix”.
fn filter(filter: &Value) -> String {
    let field = match text(filter, "field") {
        "title" => "its title",
        "author" => "its author",
        "source" => "its branch",
        "target" => "the branch it goes into",
        "check" => "a failed check",
        "comment" => "the comment",
        "commenter" => "who commented",
        _ => "its label",
    };
    let value = trim(text(filter, "value"));
    let compared = match text(filter, "match") {
        "contains" => format!("contains “{value}”"),
        "excludes" => format!("doesn’t contain “{value}”"),
        "is" => format!("is “{value}”"),
        "isNot" => format!("isn’t “{value}”"),
        _ => format!("matches /{value}/"),
    };
    format!("{field} {compared}")
}
