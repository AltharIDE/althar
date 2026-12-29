//! What Claude Code and Codex answered, from what their commands printed.

use althar_agents::json::{fields, parse, text};
use althar_agents::system::Computer;
use althar_kit::js;
use serde_json::Value;

use super::files::named;
use super::{ClaudeHeard, CodexHeard, SettingsError, SkillError, Warned};

/// Each line of what a command printed that is a JSON object.
fn messages_in(printed: &str) -> Vec<Value> {
    let lines = printed.split('\n');
    let objects = lines.filter(|line| js::trim(line).starts_with('{'));
    let read = objects.filter_map(|line| parse(line).ok());
    read.filter(Value::is_object).collect()
}

/// Claude Code's answer to one of its control requests, by the request's id.
fn claude_answer(messages: &[Value], id: &str) -> Option<Value> {
    messages.iter().find_map(|message| {
        let response = fields(message.get("response"));
        let is = message.get("type").and_then(Value::as_str) == Some("control_response")
            && text(response, "request_id") == Some(id)
            && text(response, "subtype") == Some("success");
        let answer = response.and_then(|response| response.get("response"));
        is.then(|| {
            answer
                .filter(|answer| answer.is_object())
                .cloned()
                .unwrap_or_default()
        })
    })
}

/// What Claude Code's `initialize` and `get_settings` answered: the agents it loaded, and the settings files it skipped.
/// Both whole, or it hasn't answered: a half is never kept as what it said.
pub fn claude_answers(printed: &str) -> Option<ClaudeHeard> {
    let messages = messages_in(printed);
    let started = claude_answer(&messages, "althar-initialize")?;
    let settings = claude_answer(&messages, "althar-settings")?;
    let agents = started.get("agents").and_then(Value::as_array);
    let agent = |one: &Value| one.get("name")?.as_str().map(str::to_owned);
    let errors = settings.get("errors").and_then(Value::as_array);
    let error = |one: &Value| {
        let said = |name| one.get(name).and_then(Value::as_str).map(str::to_owned);
        Some(SettingsError {
            file: said("file")?,
            message: said("message")?,
            path: said("path").unwrap_or_default(),
        })
    };
    Some(ClaudeHeard {
        at: String::new(),
        agents: agents.map(|agents| agents.iter().filter_map(agent).collect()),
        errors: Some(errors.into_iter().flatten().filter_map(error).collect()),
    })
}

/// Whether what Codex printed has its answer about its skills.
pub(super) fn codex_listed(printed: &str) -> bool {
    messages_in(printed)
        .iter()
        .any(|message| is_answer(message, 2.0))
}

fn is_answer(message: &Value, id: f64) -> bool {
    message.get("id").and_then(Value::as_f64) == Some(id)
}

/// What Codex's app-server said as it started and of its skills: its warnings about a settings file, and the skills it
/// couldn't load. Its skills' answer whole, or it hasn't answered: a start alone is never kept as what it said.
pub fn codex_answers(printed: &str, theirs: &Computer) -> Option<CodexHeard> {
    let messages = messages_in(printed);
    let listed = messages.iter().find(|message| is_answer(message, 2.0))?;
    let started = |message: &&Value| {
        is_answer(message, 1.0) && message.get("result").is_some_and(Value::is_object)
    };
    messages.iter().find(started)?;
    let warned = messages.iter().filter_map(|message| {
        if message.get("method").and_then(Value::as_str) != Some("configWarning") {
            return None;
        }
        let params = fields(message.get("params"));
        let path = text(params, "path")?;
        let words = ["summary", "details"].map(|name| text(params, name));
        let words = words
            .into_iter()
            .flatten()
            .filter(|one| !js::trim(one).is_empty());
        let words = words.map(|one| match path {
            "" => one.to_owned(),
            path => one.replace(path, &named(theirs, path)),
        });
        let words = words.collect::<Vec<_>>().join(" ");
        (!words.is_empty()).then(|| Warned {
            path: path.to_owned(),
            words,
        })
    });
    let data = fields(listed.get("result")).and_then(|result| result.get("data")?.as_array());
    let errors = |entry: &Value| entry.get("errors").and_then(Value::as_array).cloned();
    let error = |one: Value| {
        let said = |name| one.get(name).and_then(Value::as_str).map(str::to_owned);
        Some(SkillError {
            path: said("path")?,
            message: said("message")?,
        })
    };
    let skills = data.map(|data| {
        let errors = data.iter().filter_map(errors).flatten();
        errors.filter_map(error).collect::<Vec<_>>()
    });
    Some(CodexHeard {
        at: String::new(),
        config: warned.collect(),
        // An error that isn't a skill's file is the list failing as a whole (a `config.toml` it can't read): it said
        // nothing of each skill.
        skills: skills.filter(|all| all.iter().all(|one| one.path.ends_with("SKILL.md"))),
    })
}
