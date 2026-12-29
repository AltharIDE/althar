//! What a service said went wrong, and what it comes to.

use std::sync::LazyLock;

use althar_kit::js::{Pattern, slice_to, trim};
use serde_json::Value;

use super::allowance::retry_at_of;
use super::fetch::Headers;
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Fields, Num, entries, parse};
use crate::model::Product;
use crate::shape::{Either, Shape as _, shape};

/// How much of a service's own words a failure keeps.
pub(crate) const MESSAGE_KEPT: usize = 300;

shape! {
    /// A service's error: a message, however it shapes it, under any of the names services use.
    struct ErrorBody {
        message?: Value,
        error?: Value,
        // A list on GitHub and GraphQL; by field on Jira, beside its `errorMessages`.
        errors?: Either<Vec<Value>, Fields>,
        error_messages("errorMessages")?: Vec<String>,
        error_description?: String,
        // ClickUp's, beside its ECODE.
        err?: String,
    }

    /// Bitbucket Cloud's error: a message, and what it is about, in words or, for missing scopes, as data.
    struct NestedError {
        message: String,
        detail?: Value,
    }
}

/// A message's words, however the service shapes it: a string, a list of them (GitLab's "already exists"), or lists by field
/// (GitLab's validation errors, `{ title: ["can't be blank"] }`).
fn words_of(said: &Value) -> String {
    let joined = |all: Vec<String>| {
        let said: Vec<String> = all.into_iter().filter(|words| !words.is_empty()).collect();
        said.join("; ")
    };
    match said {
        Value::String(text) => text.clone(),
        Value::Array(all) => joined(all.iter().map(words_of).collect()),
        Value::Object(fields) => {
            let field = |(field, words): (&str, &Value)| {
                let text = words_of(words);
                if text.is_empty() || field == "base" {
                    text
                } else {
                    format!("{field} {text}")
                }
            };
            joined(entries(fields).into_iter().map(field).collect())
        }
        _ => String::new(),
    }
}

althar_kit::js::patterns! {
    /// A page's scripts and styles, with what is in them.
    SCRIPTS = any_case(r"<script\b[^>]*>[\s\S]*?<\/script[^>]*>|<style\b[^>]*>[\s\S]*?<\/style[^>]*>");
    /// A tag.
    TAGS = any_case(r"<\/?[a-z][a-z0-9-]*(?:\s[^<>]*|\s*\/?)>");
    /// Spaces.
    SPACES = new(r"\s+");
    /// A size an upload may not pass, in a service's words.
    UPLOAD_SIZE = any_case(r"(?:less than|max(?:imum)?(?: allowed)?(?: attachment| file)? ?size(?: is|:)?\s*|exceeds?(?: the)?(?: maximum)?(?: attachment)?(?: size)?(?: of)?)\s*(\d+(?:\.\d+)?)\s*(MiB|MB|KiB|KB)");
}

/// Text with each `&…;` that `read` reads made what it stands for.
fn unescaped(text: &str, read: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let name = from.strip_prefix('&').unwrap_or_default();
        let ended = name.find(|c: char| !c.is_ascii_alphanumeric() && c != '#');
        let whole = ended.filter(|end| name[*end..].starts_with(';'));
        match whole.and_then(|end| Some((read(&name[..end])?, &name[end + 1..]))) {
            Some((stood_for, after)) => {
                out.push_str(&stood_for);
                rest = after;
            }
            None => {
                out.push('&');
                rest = name;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A character by its number, `#x27` or `#39`: nothing for one that is no character.
fn numbered(name: &str) -> Option<String> {
    let code = name.strip_prefix('#')?;
    let (digits, radix) = match code.strip_prefix(['x', 'X']) {
        Some(hex) => (hex, 16),
        None => (code, 10),
    };
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
        return None;
    }
    let number = u32::from_str_radix(digits, radix).unwrap_or(u32::MAX);
    if number == 0 || number > 0x0010_FFFF {
        return Some(String::new());
    }
    // Half of a character's two is one JavaScript's text holds, and a screen shows as this.
    Some(
        char::from_u32(number)
            .unwrap_or(char::REPLACEMENT_CHARACTER)
            .to_string(),
    )
}

fn named(name: &str) -> Option<String> {
    let stands_for = match name.to_ascii_lowercase().as_str() {
        "lt" => "<",
        "gt" => ">",
        "amp" => "&",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        _ => return None,
    };
    Some(stands_for.to_owned())
}

/// Hosts' errors are text, including HTML inside a JSON message. Markup goes before what is escaped is read.
pub fn plain_error(value: &str) -> String {
    let text = SCRIPTS.replace_all(value, " ");
    let text = TAGS.replace_all(&text, " ");
    let text = unescaped(&unescaped(&text, numbered), named);
    slice_to(trim(&SPACES.replace_all(&text, " ")), MESSAGE_KEPT)
}

/// What a service said went wrong, from its JSON body or a line of plain words (Trello's), or the status's own words.
fn raw_message_of(body: &str, fallback: &str) -> String {
    let Ok(json) = parse(body) else {
        // Not JSON: a line of plain words is the service's own; a page, or nothing, and the status says it.
        let said = trim(body);
        let plain = !said.is_empty() && !said.starts_with('<') && !said.contains('\n');
        return if plain { said } else { fallback }.to_owned();
    };
    // JSON of another shape says nothing Althar can read: the status says it.
    let Some(parsed) = ErrorBody::fits(&json) else {
        return fallback.to_owned();
    };
    let first = match (&parsed.error_messages, &parsed.errors) {
        (Some(messages), _) if !messages.is_empty() => messages.first().cloned(),
        (_, Some(errors)) => {
            let first = match errors {
                Either::A(all) => all.first(),
                Either::B(fields) => entries(fields).first().map(|(_, first)| *first),
            };
            first.and_then(|first| match first {
                Value::String(text) => Some(text.clone()),
                other => other.get("message")?.as_str().map(str::to_owned),
            })
        }
        _ => None,
    };
    let said = parsed.message.as_ref().map(words_of);
    let said = joined([said, first]);
    if !said.is_empty() {
        return said;
    }
    if let Some(description) = parsed.error_description {
        return description;
    }
    if let Some(err) = parsed.err.filter(|err| !err.is_empty()) {
        return err;
    }
    let error = parsed.error.unwrap_or_default();
    if let Value::String(text) = error {
        return text;
    }
    let words = NestedError::fits(&error).map(|nested| {
        let detail = nested.detail.as_ref().and_then(Value::as_str);
        joined([Some(nested.message), detail.map(str::to_owned)])
    });
    let words = words.filter(|words| !words.is_empty());
    words.unwrap_or_else(|| fallback.to_owned())
}

/// Those that say something, a colon between.
fn joined(parts: [Option<String>; 2]) -> String {
    let said: Vec<String> = parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    said.join(": ")
}

/// What a service said went wrong, in plain words; `fallback` where it said nothing.
pub fn message_of(body: &str, fallback: &str) -> String {
    let said = plain_error(&raw_message_of(body, fallback));
    if said.is_empty() {
        plain_error(fallback)
    } else {
        said
    }
}

/// Classifies an answer that isn't a success; `fallback` is what it says where the answer has no words of its own.
pub fn failure_of(
    product: Product,
    status: u16,
    headers: &Headers,
    body: &str,
    now: i64,
    fallback: Option<&str>,
) -> ConnectorFailed {
    let own = status.to_string();
    let message = message_of(body, fallback.unwrap_or(&own));
    let failed =
        |reason| ConnectorFailed::new(product, reason, message.as_str()).with_status(status);
    let spent = headers.get("x-ratelimit-remaining").as_deref() == Some("0");
    if status == 429 || (status == 403 && (spent || headers.has("retry-after"))) {
        return ConnectorFailed {
            retry_at: retry_at_of(headers, now),
            ..failed(Reason::RateLimited)
        };
    }
    let reason = match status {
        401 => Reason::Unauthorized,
        403 => Reason::Forbidden,
        404 | 410 => Reason::NotFound,
        500.. => Reason::Unreachable,
        _ => Reason::Rejected,
    };
    ConnectorFailed {
        upload_limit: upload_limit(&UPLOAD_SIZE, &message),
        ..failed(reason)
    }
}

/// How many bytes an upload may have, where a refusal says.
fn upload_limit(size: &LazyLock<Pattern>, message: &str) -> Option<Num> {
    let [_, number, unit] = size.exec::<3>(message)?;
    let unit = match unit?.to_ascii_lowercase().as_str() {
        "mib" => 1024.0 * 1024.0,
        "mb" => 1_000_000.0,
        "kib" => 1024.0,
        _ => 1000.0,
    };
    Some(Num(number?.parse::<f64>().ok()? * unit))
}
