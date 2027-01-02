//! What each of the protocol's requests takes, read as the TypeScript's SDK reads it, whose own words for what doesn't
//! fit (zod's) an agent's client is answered with. Of what a client says it can do, only that it says so is read: nothing
//! here depends on it.

use althar_rules::json::Json;

use crate::json::quoted;

/// What doesn't fit, and where in the message.
struct Issue {
    expected: &'static str,
    at: Vec<&'static str>,
    received: &'static str,
}

/// What is read of the params as they are looked through, and what didn't fit.
struct Reading<'a> {
    params: Option<&'a Json>,
    issues: Vec<Issue>,
}

fn kind(value: Option<&Json>) -> &'static str {
    match value {
        None => "undefined",
        Some(Json::Null) => "null",
        Some(Json::Bool(_)) => "boolean",
        Some(Json::Number(_)) => "number",
        Some(Json::String(_)) => "string",
        Some(Json::Array(_)) => "array",
        Some(Json::Object(_)) => "object",
    }
}

impl<'a> Reading<'a> {
    /// The params a request has to have.
    fn of(params: Option<&'a Json>) -> Result<Self, String> {
        let mut reading = Self {
            params,
            issues: Vec::new(),
        };
        if params.is_none() {
            reading.wrong("object", &[], None);
            return Err(reading.written());
        }
        Ok(reading)
    }

    fn wrong(&mut self, expected: &'static str, at: &[&'static str], value: Option<&Json>) {
        self.issues.push(Issue {
            expected,
            at: at.to_vec(),
            received: kind(value),
        });
    }

    /// The value at a place, where it is of the kind expected; where it isn't, an issue, unless it may be left out and is.
    fn take(
        &mut self,
        expected: &'static str,
        at: &[&'static str],
        optional: bool,
    ) -> Option<&'a Json> {
        let mut value = self.params;
        for name in at {
            value = value.and_then(|value| value.field(name));
        }
        let wanted = if expected == "record" {
            "object"
        } else {
            expected
        };
        if kind(value) == wanted {
            return value;
        }
        if value.is_some() || !optional {
            self.wrong(expected, at, value);
        }
        None
    }

    /// The issues, as `JSON.stringify(issues, null, 2)` has them.
    fn written(&self) -> String {
        let issue = |issue: &Issue| {
            let path: Vec<String> = (["params"].iter().chain(&issue.at))
                .map(|name| format!("      {}", quoted(name)))
                .collect();
            format!(
                "  {{\n    \"expected\": \"{0}\",\n    \"code\": \"invalid_type\",\n    \"path\": [\n{1}\n    ],\n    \"message\": \"Invalid input: expected {0}, received {2}\"\n  }}",
                issue.expected,
                path.join(",\n"),
                issue.received
            )
        };
        let issues: Vec<String> = self.issues.iter().map(issue).collect();
        format!("[\n{}\n]", issues.join(",\n"))
    }

    fn done<T>(self, read: Option<T>) -> Result<T, String> {
        match read {
            Some(read) if self.issues.is_empty() => Ok(read),
            _ => Err(self.written()),
        }
    }
}

/// `initialize`: the version its client asks for.
pub(super) fn initialize(params: Option<&Json>) -> Result<String, String> {
    let mut reading = Reading::of(params)?;
    let version = reading.take("string", &["protocolVersion"], false);
    reading.take("object", &["capabilities"], false);
    if reading.take("object", &["clientInfo"], false).is_some() {
        reading.take("string", &["clientInfo", "name"], false);
        reading.take("string", &["clientInfo", "title"], true);
        reading.take("array", &["clientInfo", "icons"], true);
        reading.take("string", &["clientInfo", "version"], false);
        reading.take("string", &["clientInfo", "websiteUrl"], true);
        reading.take("string", &["clientInfo", "description"], true);
    }
    let version = version.and_then(Json::text).map(str::to_owned);
    reading.done(version)
}

/// `tools/list`: nothing of it is heeded, as there is one page.
pub(super) fn list(params: Option<&Json>) -> Result<(), String> {
    let Some(params) = params else {
        return Ok(());
    };
    let mut reading = Reading::of(Some(params))?;
    reading.take("string", &["cursor"], true);
    reading.done(Some(()))
}

/// `tools/call`: the tool's name, and what it is given, an object with nothing in it where that is left out.
pub(super) fn call(params: Option<&Json>) -> Result<(String, Json), String> {
    let mut reading = Reading::of(params)?;
    if reading.take("object", &["task"], true).is_some() {
        reading.take("number", &["task", "ttl"], true);
    }
    let name = reading.take("string", &["name"], false);
    let input = reading.take("record", &["arguments"], true).cloned();
    let input = input.unwrap_or_else(|| Json::Object(std::iter::empty().collect()));
    reading.done(
        name.and_then(Json::text)
            .map(|name| (name.to_owned(), input)),
    )
}

/// Whether a request asks to be made a task of the protocol's, which this server has none of.
pub(super) fn asks_for_a_task(params: Option<&Json>) -> bool {
    let Some(task) = params.and_then(|params| params.field("task")) else {
        return false;
    };
    task.object().is_some() && matches!(task.field("ttl"), None | Some(Json::Number(_)))
}
