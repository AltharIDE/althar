//! What JavaScript's strings do that Rust's don't, for the helpers ported from the web kit to read text as it reads
//! it: a length counted in UTF-16 units, and its whitespace (`\s`, `trim()`), which differs from Unicode's by two
//! characters.

/// Whether `c` is whitespace to JavaScript (`/\s/`, `trim()`): Unicode's spaces and the line terminators, and the BOM,
/// but not U+0085, which Unicode counts and JavaScript doesn't.
pub(crate) fn is_space(c: char) -> bool {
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
pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `text.trimStart()`.
pub(crate) fn trim_start(text: &str) -> &str {
    text.trim_start_matches(is_space)
}

/// `text.trimEnd()`.
pub(crate) fn trim_end(text: &str) -> &str {
    text.trim_end_matches(is_space)
}

/// `text.length`: its length in UTF-16 units.
pub(crate) fn length(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `text.slice(0, units)`, cut before the character that would pass `units` UTF-16 units. Where `units` falls inside
/// a character of two units JavaScript keeps half of it, which a Rust string can't: that character goes whole.
pub(crate) fn slice_to(text: &str, units: usize) -> &str {
    let mut count = 0;
    for (at, c) in text.char_indices() {
        count += c.len_utf16();
        if count > units {
            return &text[..at];
        }
    }
    text
}
