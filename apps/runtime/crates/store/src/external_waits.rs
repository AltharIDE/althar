//! What a step waits on outside Althar, as its held attempt keeps it
//! (packages/runtime/src/workflow/runs/externalWaits.ts). It is here, below the workflow and the reads, which both read it.

use althar_domain::Timestamp;
use althar_record::fields;
use althar_record::json::Json;
use serde::{Deserialize, Deserializer};

/// What a pull request is waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Until {
    Merged,
    ChecksComplete,
    ChecksPassed,
    Changed,
}

impl Until {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Merged => "merged",
            Self::ChecksComplete => "checks_complete",
            Self::ChecksPassed => "checks_passed",
            Self::Changed => "changed",
        }
    }
}

/// What a commit's checks are waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChecksUntil {
    ChecksComplete,
    ChecksPassed,
}

impl ChecksUntil {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ChecksComplete => "checks_complete",
            Self::ChecksPassed => "checks_passed",
        }
    }
}

/// What a condition is of: something on a code host, in a repository as its lead named it, on the connection that reaches it
/// and by its path there; or a time.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Target {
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

impl Target {
    pub fn json(&self) -> Json {
        let texts = |path: &[String]| Json::List(path.iter().map(Json::from).collect());
        match self {
            Self::PullRequest {
                repository,
                number,
                until,
                connection_id,
                path,
            } => fields! {
                "kind" => "pull_request",
                "repository" => repository,
                "number" => *number,
                "until" => until.as_str(),
                "connectionId" => connection_id,
                "path" => texts(path),
            },
            Self::Checks {
                repository,
                reference,
                until,
                connection_id,
                path,
            } => fields! {
                "kind" => "checks",
                "repository" => repository,
                "ref" => reference,
                "until" => until.as_str(),
                "connectionId" => connection_id,
                "path" => texts(path),
            },
            Self::Time { at } => fields! { "kind" => "time", "at" => at.as_str() },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Condition {
    pub target: Target,
    /// What was seen of it last, to say when it changes.
    #[serde(deserialize_with = "Option::deserialize")]
    pub seen: Option<String>,
    #[serde(default, deserialize_with = "said")]
    pub met: Option<bool>,
}

impl Condition {
    fn json(&self) -> Json {
        fields! { "target" => self.target.json(), "seen" => self.seen.clone(), "met" if self.met }
    }
}

/// Whether one of its conditions ends a wait, or all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Any,
    All,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::All => "all",
        }
    }
}

/// A wait, kept on the held attempt.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalWait {
    pub reason: String,
    pub conditions: Vec<Condition>,
    pub mode: Mode,
    /// How many of the person's words the lead had read as it began to wait: words since then take the wait back.
    #[serde(default, deserialize_with = "said")]
    pub words_read: Option<i64>,
    #[serde(deserialize_with = "time")]
    pub since: Timestamp,
    #[serde(deserialize_with = "time")]
    pub deadline: Timestamp,
    #[serde(deserialize_with = "time")]
    pub next_check: Timestamp,
    #[serde(deserialize_with = "time_or_null")]
    pub last_check: Option<Timestamp>,
    pub failures: i64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub error: Option<String>,
    /// The first look past its deadline that couldn't tell whether it was met: it is looked at for an hour from there.
    #[serde(default, deserialize_with = "some_time")]
    pub unread_since: Option<Timestamp>,
}

impl ExternalWait {
    /// It as the record keeps it.
    pub fn json(&self) -> Json {
        let conditions = self.conditions.iter().map(Condition::json);
        fields! {
            "reason" => &self.reason,
            "conditions" => Json::List(conditions.collect()),
            "mode" => self.mode.as_str(),
            "wordsRead" if self.words_read,
            "since" => self.since.as_str(),
            "deadline" => self.deadline.as_str(),
            "nextCheck" => self.next_check.as_str(),
            "lastCheck" => self.last_check.map(|at| at.to_string()),
            "failures" => self.failures,
            "error" => self.error.clone(),
            "unreadSince" if self.unread_since.map(|at| at.to_string()),
        }
    }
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

fn some_time<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Timestamp>, D::Error> {
    time(from).map(Some)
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
        let count = |text: &str| external_wait_of(Some(text)).map(|wait| wait.words_read);
        assert_eq!(count(&wait(r#""wordsRead":3,"#, time)), Some(Some(3)));
        assert_eq!(count(&wait("", &format!("{time},{pull}"))), Some(None));
        assert_eq!(count(&wait(r#""wordsRead":null,"#, time)), None);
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

    #[test]
    fn a_wait_is_kept_as_it_was_read() {
        let kept = concat!(
            r#"{"reason":"the release","conditions":[{"target":{"kind":"pull_request","repository":"api","number":4,"until":"merged","#,
            r#""connectionId":"c","path":["a","b"]},"seen":"x","met":true},{"target":{"kind":"checks","repository":"api","ref":"main","#,
            r#""until":"checks_passed","connectionId":"c","path":["a","b"]},"seen":null},{"target":{"kind":"time","at":"2026-12-02T09:00:00.000Z"},"#,
            r#""seen":null}],"mode":"all","wordsRead":3,"since":"2026-12-01T09:00:00.000Z","deadline":"2026-12-02T09:00:00.000Z","#,
            r#""nextCheck":"2026-12-01T09:05:00.000Z","lastCheck":null,"failures":2,"error":"Away.","unreadSince":"2026-12-02T09:00:30.000Z"}"#
        );
        let read = external_wait_of(Some(&format!(r#"{{"externalWait":{kept}}}"#))).unwrap();
        assert_eq!(read.json().text(), kept);
    }
}
