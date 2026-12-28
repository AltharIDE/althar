//! JavaScript's rules for text, where what the TypeScript made of git's words was made by them and the same must come of
//! it here: what `trim` and `\s` take as space, where a line ends for `^` and `$`, how long a text is, and how two order.

use std::cmp::Ordering;
use std::sync::LazyLock;

use icu_collator::options::CollatorOptions;
use icu_collator::{Collator, CollatorBorrowed};

/// What JavaScript takes as white space (`\s`, `trim`): its white space and its line terminators.
pub(crate) fn is_space(c: char) -> bool {
    is_line_end(c)
        || matches!(
            c,
            '\t' | '\u{0B}' | '\u{0C}' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
        )
}

/// What ends a line for a pattern's `.`, and for its `^` and `$` where it reads line by line (`m`).
pub(crate) fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `text.trim()`.
pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `text.trimEnd()`.
pub(crate) fn trim_end(text: &str) -> &str {
    text.trim_end_matches(is_space)
}

/// The text without the space at its start: what follows a pattern's `\s*`.
pub(crate) fn trim_start(text: &str) -> &str {
    text.trim_start_matches(is_space)
}

/// The text up to where its line ends: what a pattern's `.*` takes.
pub(crate) fn line(text: &str) -> &str {
    text.split(is_line_end).next().unwrap_or(text)
}

/// Each place a line starts in the text, from its start: where `^` matches where a pattern reads line by line.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = &str> {
    std::iter::once(text).chain(
        text.char_indices()
            .filter(|(_, c)| is_line_end(*c))
            .filter_map(|(at, c)| text.get(at + c.len_utf8()..)),
    )
}

/// How long JavaScript says a text is: in UTF-16 units.
pub(crate) fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `text.slice(0, end)`. Where that would cut a character of two units in half JavaScript keeps the half, which its
/// text can't be written with; the replacement character it is written as then stands here.
pub(crate) fn slice_to(text: &str, end: usize) -> String {
    String::from_utf16_lossy(&text.encode_utf16().take(end).collect::<Vec<_>>())
}

/// `text.slice(start)`, a character cut in half as `slice_to` has it.
pub(crate) fn slice_from(text: &str, start: usize) -> String {
    String::from_utf16_lossy(&text.encode_utf16().skip(start).collect::<Vec<_>>())
}

/// How `toSorted()` orders two texts: by their UTF-16 units.
pub(crate) fn by_units(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// How `a.localeCompare(b)` orders two texts: by ICU's root order, which is English's. The TypeScript goes by the
/// computer's language, whose order of the letters names of branches are written in is nearly always the same.
pub(crate) fn by_language(a: &str, b: &str) -> Ordering {
    static COLLATOR: LazyLock<Option<CollatorBorrowed<'static>>> =
        LazyLock::new(|| Collator::try_new(Default::default(), CollatorOptions::default()).ok());
    match &*COLLATOR {
        Some(collator) => collator.compare(a, b),
        // Its data is compiled in, so there is always one; by their units otherwise.
        None => by_units(a, b),
    }
}

/// The text after `prefix`, whatever case its letters are in: what a pattern's `i` takes of ASCII.
pub(crate) fn after_any_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let (start, rest) = text.split_at_checked(prefix.len())?;
    start.eq_ignore_ascii_case(prefix).then_some(rest)
}

/// Whether the text has `part` in it, whatever case its letters are in.
pub(crate) fn contains_any_case(text: &str, part: &str) -> bool {
    find_any_case(text, part).is_some()
}

/// Where `part`, in ASCII, first is in the text, whatever case its letters are in.
pub(crate) fn find_any_case(text: &str, part: &str) -> Option<usize> {
    text.as_bytes()
        .windows(part.len().max(1))
        .position(|window| window.eq_ignore_ascii_case(part.as_bytes()))
}

/// The start of a text for as long as its characters pass, and what follows: a pattern's `[…]*`.
pub(crate) fn run(text: &str, passes: impl Fn(char) -> bool) -> (&str, &str) {
    let end = text.find(|c| !passes(c)).unwrap_or(text.len());
    text.split_at_checked(end).unwrap_or((text, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_as_javascript_does() {
        assert_eq!(trim("\u{FEFF}\u{A0} said \u{3000}\n"), "said");
        // NEL is space to Rust, not to JavaScript.
        assert_eq!(trim("\u{85}x"), "\u{85}x");
        assert_eq!(line("one\rtwo"), "one");
        assert_eq!(
            lines("a\r\nb\u{2028}c").collect::<Vec<_>>(),
            ["a\r\nb\u{2028}c", "\nb\u{2028}c", "b\u{2028}c", "c"]
        );
        assert_eq!(length("a😀é"), 4);
        assert_eq!(slice_to("a😀é", 2), "a\u{FFFD}");
        assert_eq!(slice_from("a😀é", 3), "é");
        assert_eq!(run("abc1", |c| c.is_ascii_alphabetic()), ("abc", "1"));
        assert_eq!(after_any_case("FATAL: x", "fatal: "), Some("x"));
        // Not at a character's edge: no match, and no panic.
        assert_eq!(after_any_case("é", "f"), None);
        assert!(contains_any_case("éBROKEN", "broken"));
        assert!(!contains_any_case("", "broken"));
    }

    #[test]
    fn orders_text_as_javascript_does() {
        // By units a character past the first plane comes before U+FF5E, though its code point is larger.
        assert_eq!(by_units("😀", "～"), Ordering::Less);
        let mut names = [
            "b", "B", "a-b", "a/b", "a_b", "ab", "A", "é", "f", "10", "9",
        ];
        names.sort_by(|a, b| by_language(a, b));
        assert_eq!(
            names,
            [
                "10", "9", "A", "a_b", "a-b", "a/b", "ab", "b", "B", "é", "f"
            ]
        );
    }
}
