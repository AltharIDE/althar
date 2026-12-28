//! The readings that take what they can use of an input and leave the rest: an install's repository, a setup's steps, a
//! review's trust, a goal's report and a canvas's fields.

use althar_kit::js;
use althar_rules::json::Json;

use crate::json::Fields;

/// The longest a goal, or a report on one, may be (`GOAL_LENGTH`, packages/contracts/src/messages/goals.ts).
const GOAL_LENGTH: usize = 4_000;

/// The input as an object, whatever it was given: an empty one for what is none.
pub fn record(input: &Json) -> Json {
    match input {
        Json::Object(_) | Json::Array(_) => input.clone(),
        _ => Fields::default().object(),
    }
}

/// The repository an input names, where it names one by a word (`namedIn`, workspace/launches/setups.ts).
pub fn repository(input: &Json) -> Option<Json> {
    let named = input.field("repository")?;
    (!js::trim(named.text()?).is_empty()).then(|| named.clone())
}

/// A setup as a lead records it: the files it copies, its commands, and what takes it down.
pub fn setup(input: &Json) -> Json {
    let texts = |name: &str| -> Json {
        let items = input.field(name).and_then(Json::array).unwrap_or_default();
        Json::Array(
            items
                .iter()
                .filter(|one| one.text().is_some())
                .cloned()
                .collect(),
        )
    };
    Fields::default()
        .with("copy", texts("copy"))
        .with("commands", texts("commands"))
        .with("teardown", texts("teardown"))
        .with_some("repository", repository(input))
        .object()
}

/// How far a review's code is to be trusted, where the input says one of the two.
pub fn how_far(input: &Json) -> Option<Json> {
    let how = input.field("how")?;
    matches!(how.text(), Some("safe" | "full")).then(|| how.clone())
}

/// A report on the turn's goal: a status and a short report (`goalReportOf`, sessions/threadGoals.ts).
pub fn goal_report(input: &Json) -> Result<Json, String> {
    let given = match (
        input.field("status"),
        input.field("detail"),
        input.field("turn"),
    ) {
        (Some(status), Some(detail), Some(turn)) => (status.text(), detail.text(), turn.text()),
        _ => (None, None, None),
    };
    let detail = js::trim(given.1.unwrap_or_default());
    match given.0 {
        Some(status @ ("progress" | "complete" | "blocked"))
            if !detail.is_empty() && js::length(detail) <= GOAL_LENGTH =>
        {
            Ok(Fields::default()
                .with("status", status)
                .with("detail", detail)
                .with("turn", given.2)
                .object())
        }
        _ => Err(
            "Give a progress update, completion evidence, or a blocker in a short report."
                .to_owned(),
        ),
    }
}
