//! What JavaScript means by a string's length, order and whitespace. The rules were first written in TypeScript and the
//! homes still call them from there, so a name's length, the order of a sorted list and what counts as a space are
//! JavaScript's, never Rust's own.

use std::cmp::Ordering;

/// A string's `length` in JavaScript: its UTF-16 code units.
pub fn len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// JavaScript's `<` on strings, and its default `sort`: by UTF-16 code unit. Unlike `localeCompare` it is the same on
/// every computer, whatever its locale.
pub fn order(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// What `\s` and `trim` take as space in JavaScript.
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `text.trim()`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_orders_as_javascript_does() {
        assert_eq!(len("Ünïcödé"), 7);
        assert_eq!(len("😀"), 2);
        // U+FF5E sorts after U+1F600 by code point, before it by UTF-16 unit, as JavaScript sorts.
        assert_eq!(order("\u{FF5E}", "😀"), Ordering::Greater);
        assert_eq!(order("B", "a"), Ordering::Less);
    }

    #[test]
    fn trims_javascript_space_only() {
        assert_eq!(trim("\u{FEFF}\u{A0} x \u{3000}"), "x");
        // NEL is space to Rust, not to JavaScript.
        assert_eq!(trim("\u{85}x"), "\u{85}x");
    }
}
