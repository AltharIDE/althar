//! An agent's question in a line (packages/runtime/src/policy/permissions/questions.ts): the headline a card says it by,
//! and the background it clamps.

use std::sync::LazyLock;

use althar_kit::js;
use regex::Regex;

/// JavaScript's white space, within a set.
const SPACE: &str = r"\t\n\x0B\x0C\r \u{A0}\u{1680}\u{2000}-\u{200A}\u{2028}\u{2029}\u{202F}\u{205F}\u{3000}\u{FEFF}";

/// Markdown's marks, each with what stands in its place.
static MARKS: LazyLock<[(Regex, &str); 4]> = LazyLock::new(|| {
    [
        (pattern(r"(?s)```.*?```"), " "),
        (pattern(r"`([^`]*)`"), "$1"),
        (pattern(r"\[([^\]]*)\]\([^)]*\)"), "$1"),
        (pattern(r"\*\*|__|~~"), ""),
    ]
});

/// What a line starts with that is a mark: a heading's, a list's, a quote's.
static STARTS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r"^[{SPACE}]{{0,3}}(?:#{{1,6}}[{SPACE}]+|[-*+][{SPACE}]+|[0-9]+[.)][{SPACE}]+|>[{SPACE}]?)"
    ))
});

fn pattern(text: &str) -> Regex {
    Regex::new(text).unwrap_or_else(|error| panic!("a pattern here that doesn't compile: {error}"))
}

/// Markdown's marks taken off, as a line shows words: code, emphasis, headings, list marks, links (`plain`).
fn plain(text: &str) -> String {
    let mut text = text.to_owned();
    for (mark, with) in MARKS.iter() {
        text = mark.replace_all(&text, *with).into_owned();
    }
    let mut kept = String::with_capacity(text.len());
    // Each line's start, as JavaScript has lines, the one a mark's own white space ran on to among them.
    let mut line = true;
    let mut rest = text.as_str();
    while let Some(first) = rest.chars().next() {
        let mark = STARTS.find(rest).filter(|_| line).map_or(0, |at| at.end());
        let taken = if mark > 0 { mark } else { first.len_utf8() };
        if mark == 0 {
            kept.push(first);
        }
        line = rest[..taken].ends_with(['\n', '\r', '\u{2028}', '\u{2029}']);
        rest = &rest[taken..];
    }
    let words: Vec<&str> = kept
        .split(js::is_space)
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

/// How long a card's headline may be: a decision in a few words, not a paragraph.
const HEADLINE_LENGTH: usize = 110;

/// A question as a card says it (`headlineOf`): its first sentence, plain, cut at a word where even that runs long.
pub fn headline_of(asked: &str) -> String {
    headline(&plain(asked))
}

fn headline(words: &str) -> String {
    let ends = words
        .char_indices()
        .find(|(at, c)| {
            matches!(c, '.' | '?' | '!')
                && matches!(words[at + 1..].chars().next(), None | Some(' '))
        })
        .map(|(at, _)| at + 1);
    let first = &words[..ends.unwrap_or(words.len())];
    if js::length(first) <= HEADLINE_LENGTH {
        return first.to_owned();
    }
    let cut = js::slice_to(first, HEADLINE_LENGTH - 1);
    let at = cut.rfind(' ').filter(|at| *at > 0).unwrap_or(cut.len());
    let kept = cut[..at].trim_end_matches(|c| ",;:".contains(c) || js::is_space(c));
    format!("{kept}…")
}

/// What a question says after its headline (`backgroundOf`): the background a card clamps, empty where the headline was
/// all of it.
pub fn background_of(asked: &str) -> String {
    let words = plain(asked);
    let head = headline(&words);
    if head.ends_with('…') {
        return words;
    }
    js::trim(words.strip_prefix(&head).unwrap_or(&words)).to_owned()
}
