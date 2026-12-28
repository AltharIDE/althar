//! What an automation is, as the store keeps it: read by the schema's own rules (packages/contracts/src/automations), a
//! few of which the wire's types weren't made with, as `api.schema.json` doesn't say them.

use althar_kit::js::is_space;
use althar_wire::generated::AutomationDefinition;
use serde_json::Value;

/// An automation's definition, or none where it breaks a rule of its schema.
pub fn definition(value: Value) -> Option<AutomationDefinition> {
    let kept = value.get("schedule").is_some_and(schedule_holds);
    let definition = althar_wire::server::decode(value).ok()?;
    kept.then_some(definition)
}

/// What a schedule's schema asks beside its shape: a time of day, words in what a filter compares with, and filters on
/// what its event can be narrowed by. That a pattern reads as JavaScript's isn't asked here: the call that set it did.
fn schedule_holds(schedule: &Value) -> bool {
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let every = text(schedule, "every").unwrap_or_default();
    let filters = schedule.get("only").and_then(Value::as_array);
    text(schedule, "at").is_none_or(|at| every != "week" || is_time_of_day(&at))
        && text(schedule, "label").is_none_or(|label| every != "issueLabeled" || says(&label))
        && filters.into_iter().flatten().all(|filter| {
            text(filter, "value").is_some_and(|value| says(&value))
                && text(filter, "field").is_some_and(|field| fields_of(&every).contains(&&*field))
        })
}

/// `/\S/`.
fn says(text: &str) -> bool {
    text.chars().any(|one| !is_space(one))
}

/// `TimeOfDay`, `^([01]\d|2[0-3]):[0-5]\d$`: `09:30`.
fn is_time_of_day(text: &str) -> bool {
    let two = |part: &str| part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit());
    text.split_once(':')
        .is_some_and(|(hour, minute)| two(hour) && two(minute) && hour < "24" && minute < "60")
}

/// `EVENT_FIELDS`: what each event can be narrowed by.
fn fields_of(event: &str) -> &'static [&'static str] {
    match event {
        "pullRequestOpened"
        | "reviewRequested"
        | "pullRequestPushed"
        | "pullRequestConflicted"
        | "pullRequestApproved"
        | "changesRequested"
        | "pullRequestMerged"
        | "pullRequestClosed" => &["title", "author", "source", "target"],
        "checksFailed" => &["title", "author", "source", "target", "check"],
        "pullRequestCommented" | "mentioned" => &[
            "comment",
            "commenter",
            "title",
            "author",
            "source",
            "target",
        ],
        "branchChecksFailed" => &["check"],
        "issueOpened" | "issueAssigned" => &["title", "label"],
        "issueLabeled" => &["title"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_schedule_is_held_to_its_rules() {
        let week = |at: &str| schedule_holds(&json!({ "every": "week", "days": [1], "at": at }));
        assert!(week("09:30") && week("23:59") && week("00:00"));
        assert!(!week("24:00") && !week("9:30") && !week("09:60") && !week("09:30 "));
        let only = |every: &str, field: &str, value: &str| {
            schedule_holds(
                &json!({ "every": every, "only": [{ "field": field, "match": "is", "value": value }] }),
            )
        };
        assert!(only("checksFailed", "check", "lint"));
        assert!(!only("pullRequestOpened", "check", "lint"));
        assert!(!only("branchPushed", "title", "x"));
        assert!(!only("issueOpened", "title", " \u{a0}"));
        assert!(!schedule_holds(
            &json!({ "every": "issueLabeled", "label": " " })
        ));
    }
}
