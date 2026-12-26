//! A release's notes as What's new reads them (`screens/WhatsNew/notes.ts`): the kit's own shape for them, which the
//! site's changelog fits, and how a line is read: its name, where it starts with one ("Goals: give a task's lead…").

use std::cmp::Ordering;

use althar_words::dates::{self, Day};
use gpui_kit::SharedString;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    New,
    Improved,
    Fixed,
}

impl ChangeKind {
    /// The kinds, in the order the notes give them.
    pub const ALL: [ChangeKind; 3] = [ChangeKind::New, ChangeKind::Improved, ChangeKind::Fixed];
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ReleaseChange {
    pub kind: ChangeKind,
    /// One line; `code` in backticks.
    pub text: SharedString,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ReleaseNotes {
    /// As words: 0.10.0.
    pub version: SharedString,
    /// The day it was published, as an ISO date: 2026-11-20.
    pub date: SharedString,
    /// What it's about, in a few words.
    pub title: SharedString,
    pub changes: Vec<ReleaseChange>,
}

/// A line's name, where it starts with a short one before a colon, and the rest, its first letter raised.
pub fn named(text: &str) -> (Option<&str>, String) {
    match text.find(": ") {
        Some(at) if at > 0 && text[..at].encode_utf16().count() <= 34 => {
            let rest = &text[at + 2..];
            let mut letters = rest.chars();
            let first = letters.next().map(|first| first.to_uppercase().to_string());
            (
                Some(&text[..at]),
                first.unwrap_or_default() + letters.as_str(),
            )
        }
        _ => (None, text.to_owned()),
    }
}

/// 20 November, in the locale dates are written in; the ISO date itself where it isn't one.
pub fn dated(iso: &str) -> SharedString {
    iso.parse()
        .map_or_else(|_| iso.to_owned(), |at| dates::day(at, Day::LongMonth))
        .into()
}

/// Orders two versions, 0.9.0 before 0.10.0. Parts that aren't numbers count as 0.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let parts = |version: &str| -> Vec<u64> {
        (version.split(['.', '+', '-']))
            .map(|part| {
                let digits = part.find(|c: char| !c.is_ascii_digit());
                part[..digits.unwrap_or(part.len())].parse().unwrap_or(0)
            })
            .collect()
    };
    let (x, y) = (parts(a), parts(b));
    (0..x.len().max(y.len()))
        .map(|i| {
            let at = |parts: &[u64]| parts.get(i).copied().unwrap_or(0);
            at(&x).cmp(&at(&y))
        })
        .find(|order| order.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// A line's stretches, in order: words, and `code` set in backticks (true).
pub fn stretches(text: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let (mut rest, mut words) = (text, String::new());
    while let Some(at) = rest.find('`') {
        let after = &rest[at + 1..];
        match after.find('`') {
            Some(end) if end > 0 => {
                words.push_str(&rest[..at]);
                if !words.is_empty() {
                    out.push((std::mem::take(&mut words), false));
                }
                out.push((after[..end].to_owned(), true));
                rest = &after[end + 1..];
            }
            // A backtick that sets nothing is one of the words.
            _ => {
                words.push_str(&rest[..=at]);
                rest = after;
            }
        }
    }
    words.push_str(rest);
    if !words.is_empty() {
        out.push((words, false));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_starts_with_its_name_where_that_is_short() {
        assert_eq!(
            named("Goals: give a lead one"),
            (Some("Goals"), "Give a lead one".to_owned())
        );
        let long = "What it says before its colon is long: so it has none";
        assert_eq!(named(long), (None, long.to_owned()));
        assert_eq!(named(": nothing").0, None);
    }

    #[test]
    fn a_date_is_said_by_its_day_and_month() {
        dates::write_in("en-US");
        assert_eq!(dated("2026-11-20"), "November 20");
        assert_eq!(dated("soon"), "soon");
        assert_eq!(dated("2026-13-01"), "2026-13-01");
    }

    #[test]
    fn versions_go_by_their_numbers() {
        assert_eq!(compare_versions("0.10.0", "0.9.0"), Ordering::Greater);
        assert_eq!(compare_versions("0.9", "0.9.0"), Ordering::Equal);
        assert_eq!(compare_versions("0.9.0-beta", "0.9.1"), Ordering::Less);
    }

    #[test]
    fn code_is_what_backticks_hold() {
        let said = |text| stretches(text);
        assert_eq!(
            said("Type `/goal` and go"),
            [
                ("Type ".to_owned(), false),
                ("/goal".to_owned(), true),
                (" and go".to_owned(), false)
            ]
        );
        assert_eq!(said("a ` b"), [("a ` b".to_owned(), false)]);
        assert_eq!(said("`` b"), [("`` b".to_owned(), false)]);
    }
}
