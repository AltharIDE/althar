//! What another tool wrote, read a field at a time: each reader takes what it knows and passes over the rest.

use std::fs::DirEntry;
use std::path::Path;

use althar_agents::dates::{date_parse, iso};
use althar_kit::js::trim;
use althar_record::json::Json;

/// A text with something in it, trimmed; none for anything else.
pub fn text(value: Option<&Json>) -> Option<String> {
    match value {
        Some(Json::Text(text)) => said(text),
        _ => None,
    }
}

/// A text trimmed; none where nothing is left of it.
pub fn said(text: &str) -> Option<String> {
    let text = trim(text);
    (!text.is_empty()).then(|| text.to_owned())
}

/// An object, where a value is one.
pub fn record(value: Option<&Json>) -> Option<&Json> {
    value.filter(|value| matches!(value, Json::Fields(_)))
}

/// A list's items; none of anything else.
pub fn list(value: Option<&Json>) -> &[Json] {
    match value {
        Some(Json::List(items)) => items,
        _ => &[],
    }
}

pub fn is_true(value: Option<&Json>) -> bool {
    value == Some(&Json::Bool(true))
}

/// The JSON a text holds.
pub fn parsed(value: Option<&Json>) -> Option<Json> {
    match value {
        Some(Json::Text(text)) => Json::parse(text).ok(),
        _ => None,
    }
}

/// An object written on a line of its own.
pub fn entry(line: &str) -> Option<Json> {
    Json::parse(line)
        .ok()
        .filter(|entry| matches!(entry, Json::Fields(_)))
}

/// A time a tool wrote as an ISO text or epoch milliseconds or seconds, as ISO.
pub fn iso_of(value: Option<&Json>) -> Option<String> {
    match value? {
        Json::Number(at) if at.is_finite() && *at > 0.0 => {
            let at = if *at < 1e11 { *at * 1000.0 } else { *at };
            #[expect(
                clippy::cast_possible_truncation,
                reason = "a date is cut to its milliseconds"
            )]
            iso(at as i64)
        }
        Json::Text(at) => iso(date_parse(at)?),
        _ => None,
    }
}

/// A folder's entries by name, as Node lists them, so what stands alike otherwise keeps its order; none of one that can't
/// be read.
pub fn entries_in(folder: &Path) -> Vec<DirEntry> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut entries: Vec<_> = entries.collect();
    entries.sort_by_key(DirEntry::file_name);
    entries
}
