//! What a step waits on outside Althar, as its held attempt keeps it
//! (packages/runtime/src/workflow/runs/externalWaits.ts). It is here, below the workflow and the reads, which both read it.

use althar_domain::Timestamp;
use serde::{Deserialize, Deserializer};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Until {
    Merged,
    ChecksComplete,
    ChecksPassed,
    Changed,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChecksUntil {
    ChecksComplete,
    ChecksPassed,
}

/// What a condition is of. None of it is read here but for being of its shape: a wait that isn't reads as none.
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
#[expect(dead_code, reason = "read for its shape, as the TypeScript reads it")]
enum Target {
    PullRequest {
        repository: String,
        number: i64,
        until: Until,
        connection_id: String,
        path: Vec<String>,
    },
    Checks {
        repository: String,
        #[serde(rename = "ref")]
        reference: String,
        until: ChecksUntil,
        connection_id: String,
        path: Vec<String>,
    },
    Time {
        #[serde(deserialize_with = "time")]
        at: Timestamp,
    },
}

#[derive(Deserialize)]
#[expect(dead_code, reason = "read for its shape, as the TypeScript reads it")]
struct Condition {
    target: Target,
    #[serde(deserialize_with = "Option::deserialize")]
    seen: Option<String>,
    #[serde(default, deserialize_with = "said")]
    met: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Any,
    All,
}

/// A wait, kept on the held attempt.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(dead_code, reason = "read for its shape, as the TypeScript reads it")]
pub struct ExternalWait {
    pub reason: String,
    conditions: Vec<Condition>,
    mode: Mode,
    /// How many of the person's words the lead had read as it began to wait: words since then take the wait back.
    #[serde(default, deserialize_with = "said")]
    pub instruction_count: Option<i64>,
    #[serde(deserialize_with = "time")]
    since: Timestamp,
    #[serde(deserialize_with = "time")]
    pub deadline: Timestamp,
    #[serde(deserialize_with = "time")]
    pub next_check: Timestamp,
    #[serde(deserialize_with = "time_or_null")]
    pub last_check: Option<Timestamp>,
    failures: i64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Held {
    external_wait: ExternalWait,
}

/// The wait an attempt's output keeps; none where it keeps no such thing.
pub fn external_wait_of(output: Option<&str>) -> Option<ExternalWait> {
    let held: Held = serde_json::from_str(output?).ok()?;
    (1..=16)
        .contains(&held.external_wait.conditions.len())
        .then_some(held.external_wait)
}

/// A key that may be left out, and is never null.
fn said<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

fn time<'de, D: Deserializer<'de>>(from: D) -> Result<Timestamp, D::Error> {
    let text = String::deserialize(from)?;
    text.parse().map_err(serde::de::Error::custom)
}

fn time_or_null<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Timestamp>, D::Error> {
    (Option::<String>::deserialize(from)?)
        .map(|text| text.parse().map_err(serde::de::Error::custom))
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_says_how_much_the_lead_had_read_where_it_reads() {
        let wait = |more: &str, conditions: &str| {
            format!(
                r#"{{"externalWait":{{"reason":"the release","conditions":[{conditions}],"mode":"all",{more}"since":"2026-12-01T09:00:00.000Z",
                "deadline":"2026-12-02T09:00:00.000Z","nextCheck":"2026-12-01T09:05:00.000Z","lastCheck":null,"failures":0,"error":null}}}}"#
            )
        };
        let time = r#"{"target":{"kind":"time","at":"2026-12-02T09:00:00.000Z"},"seen":null}"#;
        let pull = r#"{"target":{"kind":"pull_request","repository":"a/b","number":4,"until":"merged","connectionId":"c","path":["a","b"]},"seen":"x","met":true}"#;
        let count = |text: &str| external_wait_of(Some(text)).map(|wait| wait.instruction_count);
        assert_eq!(
            count(&wait(r#""instructionCount":3,"#, time)),
            Some(Some(3))
        );
        assert_eq!(count(&wait("", &format!("{time},{pull}"))), Some(None));
        assert_eq!(count(&wait(r#""instructionCount":null,"#, time)), None);
        assert_eq!(count(&wait("", "")), None);
        assert_eq!(
            count(&wait(
                "",
                r#"{"target":{"kind":"time","at":"soon"},"seen":null}"#
            )),
            None
        );
        assert_eq!(count("{}"), None);
        assert!(external_wait_of(None).is_none());
    }
}
