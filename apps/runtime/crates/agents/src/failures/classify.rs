//! What went wrong with a request to an agent, in the classes of docs/architecture/03's failure table, which each lead
//! somewhere else (`Failure`).
//!
//! Claude Code and Codex report failures in structured form when asked (`structured_failure`), on a
//! `session_info_update` or on the prompt's response; for every other agent, and as a fallback, the error's text is read
//! here, as the agents said it against an API host that refused, dropped or failed them.

use althar_kit::js::{self, patterns};
use serde::Serialize;
use serde_json::{Map, Value};

use super::Failure;
use super::reset::{Now, reset_time};
use crate::json::stringify;

/// A failure, classed.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Classified {
    /// What it is.
    pub failure: Failure,
    /// What the agent said.
    pub message: String,
    /// When a usage limit resets, as ISO 8601 in UTC, if the agent said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
}

/// What an agent said may carry what a log mustn't, so one printed says how much it said, never what.
impl std::fmt::Debug for Classified {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Classified")
            .field("failure", &self.failure)
            .field("message", &format_args!("{} bytes", self.message.len()))
            .field("resets_at", &self.resets_at)
            .finish()
    }
}

/// JSON-RPC's and ACP's error codes.
const AUTH_REQUIRED: f64 = -32000.0;
const INVALID_PARAMS: f64 = -32602.0;
const METHOD_NOT_FOUND: f64 = -32601.0;
/// Junie's: the JetBrains AI balance is spent.
const JUNIE_BALANCE: f64 = -32010.0;
/// Mistral Vibe's rate limit, said only once its own retries, which wait as long as Mistral asks, have run out.
const VIBE_RATE_LIMIT: f64 = -31001.0;
/// ACP's "Resource not found". Said of a session (`data.sessionId`), it is one the agent no longer has; said of a
/// resource (`data.uri`), it isn't.
const RESOURCE_NOT_FOUND: f64 = -32002.0;

patterns! {
    /// A session the agent no longer has, as an agent says it in words.
    SESSION_GONE = any_case(r"\bsession(?: [\w-]{1,80})? not found\b|\bno such session\b|\bunknown session\b");
    /// A plan or account allowance used up until a reset, in the words each agent says it (docs/plans/plan-usage.md lists
    /// them). A bare rate limit or 429 is not one: it is usually per minute.
    USAGE_LIMIT = any_case(r"usage limit|quota|plan limit|limit reached|out of (?:usage )?(?:credits|usage)|run out of (?:your )?[\w ]{0,30}credits|insufficient[\w\s]{0,20}(?:credits|balance)|hit your (?:[\w’'-]+ ){0,3}limit|reached your (?:[\w’'()-]+ ){0,3}limit|credit limit|spending[ -](?:cap|limit)|spend[ -](?:cap|limit)|rate limit for this model|payment required|status:? 402|shared budget|resource_exhausted|resource has been exhausted|exhausted your (?:capacity|quota)|capacity exhausted|provider\.(?:quota|free-limit)|membership");
    /// Limits that pass in moments, whatever words they share with a plan's: Kimi Code's concurrent requests and busy
    /// engine, OpenCode's rate limit.
    PASSING = any_case(r"concurrent request limit|provider\.rate-limit|too many requests at the moment|engine is currently overloaded");
    /// Copilot's spend limit for one session: a new session goes on, as after a full context.
    SESSION_CAP = any_case(r"limit for this session\. start a new session");
    /// A sign-in that no longer serves: Qwen OAuth's free tier ended, and another way to sign in is needed.
    GONE = any_case(r"free tier has been discontinued");
    CONTEXT_FULL = any_case(r"context (window|length|limit)|too (many|long).{0,20}tokens|prompt is too long|context.{0,20}(exceeded|full|exhausted)|maximum context");
    SIGN_IN = any_case(r"auth(entication)? required|not (logged|signed) in|please (log|sign) ?in|(log|sign) ?in to continue|unauthori[sz]ed|\b401\b|invalid api key");
    TRANSIENT = any_case(r"rate.?limit|too many requests|\b429\b|timed? ?out|econn(reset|refused|aborted)|enotfound|eai_again|etimedout|socket hang up|fetch failed|can'?t reach|(cannot|unable to) connect|connection (refused|dropped|error|lost|reset)|temporar|overloaded|high demand|internal server error|\b50[0234]\b|\b529\b|network");
    /// Claude Code's old usage-limit message, with its reset after it.
    WITH_EPOCH = new(r"\|\d{10}\b");
    /// JSON-RPC's words for an error that says nothing of its own: "Internal error", with nothing or only a colon after.
    BARE = any_case(r"^internal error:?$");
    /// The agent is trying again by itself.
    BY_ITSELF = any_case(r"\b(retrying|reconnecting)\b");
}

/// What an error's `data` says in words, where it says any: the ACP SDK puts what an agent threw in `details` and answers
/// "Internal error"; claude-agent-acp says a stopped Claude Code in `cause` and a failed command's output in `stderr`;
/// others a `reason`.
fn detail_of(data: &Value) -> Option<&str> {
    const SAYS: [&str; 8] = [
        "details",
        "message",
        "reason",
        "cause",
        "stderr",
        "error",
        "title",
        "description",
    ];
    match data {
        Value::String(text) => Some(js::trim(text)).filter(|text| !text.is_empty()),
        Value::Object(fields) => SAYS
            .iter()
            .filter_map(|key| fields.get(*key)?.as_str().map(js::trim))
            .find(|text| !text.is_empty()),
        _ => None,
    }
}

/// `String(value)`.
fn words(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(all) => {
            let each = all.iter().map(|one| match one {
                Value::Null => String::new(),
                one => words(one),
            });
            each.collect::<Vec<_>>().join(",")
        }
        Value::Object(_) => "[object Object]".to_owned(),
        plain => stringify(plain),
    }
}

/// What an error says: its code, its words, and what it carries.
struct Said<'a> {
    code: Option<f64>,
    message: String,
    data: Option<&'a Value>,
}

fn said_of(error: &Value) -> Said<'_> {
    let Value::Object(fields) = error else {
        return Said {
            code: None,
            message: words(error),
            data: None,
        };
    };
    let said = match fields.get("message") {
        Some(Value::String(said)) => said.clone(),
        _ => stringify(error),
    };
    let data = fields.get("data");
    Said {
        code: fields.get("code").and_then(Value::as_f64),
        // "Internal error" says nothing: what the agent threw, kept in its data, is the message, so it is said, classed
        // and logged. A message that says something of its own keeps it: what its data adds is in the whole answer the log
        // keeps (`raw_of`).
        message: match data.and_then(detail_of) {
            Some(detail) if BARE.test(js::trim(&said)) => detail.to_owned(),
            _ => said,
        },
        data,
    }
}

fn with_reset(failure: Failure, message: String, text: &str, now: &Now) -> Classified {
    let limited = failure == Failure::UsageLimit;
    Classified {
        failure,
        message,
        resets_at: limited.then(|| reset_time(text, now)).flatten(),
    }
}

/// Classifies an error an agent returned, from its code and text: the error as JSON-RPC has it, or the words of one
/// thrown.
pub fn classify(error: &Value, now: &Now) -> Classified {
    let Said {
        code,
        message,
        data,
    } = said_of(error);
    let carried = match data {
        None => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(data) => stringify(data),
    };
    let text = format!("{message} {carried}");
    let is = |one: f64| code == Some(one);
    // About a session the agent no longer has.
    let lost = if is(RESOURCE_NOT_FOUND) {
        !data
            .and_then(Value::as_object)
            .is_some_and(|data| data.contains_key("uri"))
    } else {
        SESSION_GONE.test(&text)
    };
    let failure = if lost {
        Failure::SessionLost
    } else if SESSION_CAP.test(&text) {
        Failure::ContextFull
    } else if PASSING.test(&text) {
        Failure::Transient
    } else if GONE.test(&text) {
        Failure::AuthRequired
    } else if WITH_EPOCH.test(&text) {
        Failure::UsageLimit
    } else if CONTEXT_FULL.test(&text) {
        // Before a plan's: "you've reached your context limit" is no plan's.
        Failure::ContextFull
    } else if is(JUNIE_BALANCE) || is(VIBE_RATE_LIMIT) || USAGE_LIMIT.test(&text) {
        Failure::UsageLimit
    } else if is(AUTH_REQUIRED) || SIGN_IN.test(&text) {
        Failure::AuthRequired
    } else if is(INVALID_PARAMS) || is(METHOD_NOT_FOUND) {
        Failure::InvalidRequest
    } else if TRANSIENT.test(&text) {
        Failure::Transient
    } else {
        Failure::Unknown
    };
    with_reset(failure, message, &text, now)
}

/// An agent's whole answer to a request that failed, for the log: its code, its message and all its data, whatever the
/// data holds, as compact JSON, cut at a few thousand characters. None for what has none of those to add, such as a thrown
/// string. Not for the person's eyes: `classify` says it in words.
pub fn raw_of(error: &Value) -> Option<String> {
    /// How much of it the log keeps, in JavaScript's units.
    const KEPT: usize = 4000;
    let fields = error.as_object()?;
    let kept: Map<String, Value> = [
        ("code", fields.get("code").filter(|code| code.is_number())),
        (
            "message",
            fields.get("message").filter(|said| said.is_string()),
        ),
        ("data", fields.get("data")),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key.to_owned(), value?.clone())))
    .collect();
    if !kept.contains_key("code") && !kept.contains_key("data") {
        return None;
    }
    let said = stringify(&Value::Object(kept));
    Some(if js::length(&said) > KEPT {
        format!("{}…", js::slice_to(&said, KEPT))
    } else {
        said
    })
}

/// How grave a failure an agent reported is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// The agent goes on: it is trying again by itself.
    Warning,
    /// The turn is over.
    Error,
}

/// A failure an agent reported in structured form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructuredFailure {
    /// The agent lost its worker, rather than a request to the model service failing.
    pub connection_lost: bool,
    /// How grave it is.
    pub severity: Severity,
    /// What it is.
    pub classified: Classified,
}

fn kind_of(category: &str, actions: &[&str]) -> Failure {
    match category {
        "limit" if actions.contains(&"retry") => Failure::Transient,
        "limit" if actions.contains(&"new_session") => Failure::ContextFull,
        "limit" => Failure::UsageLimit,
        "access" => Failure::AuthRequired,
        "request" => Failure::InvalidRequest,
        "service" | "connection" => Failure::Transient,
        _ => Failure::Unknown,
    }
}

/// Reads a failure Claude Code reported in a `session_info_update`'s `_meta`. It names a category and the actions that
/// would help, not the kind, but together they tell the kinds apart: a limit you can retry is a rate limit, one that needs
/// a new session is a full context, and one with no action is an exhausted quota.
pub fn structured_failure(meta: &Value, now: &Now) -> Option<StructuredFailure> {
    let failure = meta
        .get("jetbrains")?
        .get("air")?
        .get("sessionFailure")?
        .as_object()?;
    let text = |key: &str| failure.get(key).and_then(Value::as_str).unwrap_or_default();
    let actions: Vec<&str> = failure
        .get("actions")
        .and_then(Value::as_array)
        .map(|all| all.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let message = ["title", "details", "reason"]
        .map(text)
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let severity = match text("severity") {
        "warning" => Severity::Warning,
        _ => Severity::Error,
    };
    let kind = kind_of(text("category"), &actions);
    // A warning that the agent is trying again by itself is a short limit, though it names no action, as Claude Code's at
    // a 429.
    let passing =
        severity == Severity::Warning && kind == Failure::UsageLimit && BY_ITSELF.test(&message);
    let kind = if passing { Failure::Transient } else { kind };
    Some(StructuredFailure {
        connection_lost: severity == Severity::Error && text("category") == "connection",
        severity,
        classified: with_reset(kind, message.clone(), &message, now),
    })
}
