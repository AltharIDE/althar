//! A project's automations as an agent reads them, each in a line (`listAutomations`,
//! packages/runtime/src/coordinator/coordinator.ts), with when it runs in the contract's words.

use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};
use serde_json::Value;

use super::{failed, reading};
use crate::Queries;
use crate::automations::{self, in_line};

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
        in_line(schedule)
    )
}
