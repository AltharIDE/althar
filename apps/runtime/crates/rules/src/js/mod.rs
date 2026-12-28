//! What JavaScript means by a string's length, its spaces, its letters' case and a regular expression, where the rules
//! were written with those meanings. A string here is well formed: one half of a character outside the BMP, which a
//! JavaScript string can hold alone, is U+FFFD by the time it is read (docs/plans/native/runtime.md, 7.5), and a rule
//! that would cut such a character in two says U+FFFD where the TypeScript's text, sent on as JSON, holds half of one.
//!
//! Every place in a text is a byte's, never a UTF-16 unit's: the rules only look for ASCII characters and slice beside
//! them, so both name the same place. What counts units says so (`len`, the wildcards of `places::wildcard`).

pub mod pattern;

pub use pattern::Pattern;

/// A string's `length` in JavaScript: its UTF-16 code units.
pub fn len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// What `\s` and `trim` take as space.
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

/// What `.` doesn't match, without the `s` flag.
pub fn ends_line(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// What `\w` matches.
pub fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `text.trim()`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `text.trimStart()`.
pub fn trim_start(text: &str) -> &str {
    text.trim_start_matches(is_space)
}

/// `text.replace(/\s+/g, ' ')`.
pub fn single_spaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut spaced = false;
    for c in text.chars() {
        if is_space(c) {
            if !spaced {
                out.push(' ');
            }
            spaced = true;
        } else {
            out.push(c);
            spaced = false;
        }
    }
    out
}

/// `text.trim().split(/\s+/)`: one empty word for a text of nothing but space.
pub fn split_spaces(text: &str) -> Vec<String> {
    single_spaced(trim(text))
        .split(' ')
        .map(str::to_owned)
        .collect()
}

/// `text.slice(text.lastIndexOf(mark) + 1)`: what follows the last `mark`, or all of it.
pub fn after_last(text: &str, mark: char) -> &str {
    text.rsplit(mark).next().unwrap_or(text)
}

/// What follows the last `/` or `\`, or all of it: `text.replace(/^.*[/\\]/s, '')`.
pub fn after_last_slash(text: &str) -> &str {
    text.rsplit(['/', '\\']).next().unwrap_or(text)
}

/// `text.slice(from, to)` by bytes: empty where they are out of order, past its end or inside a character.
pub fn slice(text: &str, from: usize, to: usize) -> &str {
    text.get(from..to.min(text.len())).unwrap_or("")
}

/// `text.slice(from)` by bytes.
pub fn from(text: &str, from: usize) -> &str {
    text.get(from..).unwrap_or("")
}

/// The byte at a place, where there is one.
pub fn byte(text: &str, at: usize) -> Option<u8> {
    text.as_bytes().get(at).copied()
}

/// The character that starts at a place, where one does.
pub fn char_at(text: &str, at: usize) -> Option<char> {
    text.get(at..)?.chars().next()
}

/// Where `mark` first is at or after a place.
pub fn find_from(text: &str, mark: char, at: usize) -> Option<usize> {
    text.get(at..)?.find(mark).map(|found| at + found)
}

/// `words[at] ?? ''`.
pub fn word(words: &[String], at: usize) -> &str {
    words.get(at).map_or("", String::as_str)
}

/// `words.slice(from)`: none past the end.
pub fn rest(words: &[String], from: usize) -> &[String] {
    words.get(from..).unwrap_or(&[])
}

/// `words.slice(from, to)`: none where they are out of order.
pub fn part(words: &[String], from: usize, to: usize) -> &[String] {
    words.get(from..to.min(words.len())).unwrap_or(&[])
}

/// A list's items each once, in the order first met: `[...new Set(items)]`.
pub fn once<T: Clone + Eq + std::hash::Hash>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut seen = std::collections::HashSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(item.clone()))
        .collect()
}

/// A character as a regular expression with the `i` flag and no `u` compares it (`Canonicalize`, ECMA-262 22.2.2.7.3):
/// in upper case, but where that is more than one UTF-16 unit, or an ASCII letter for one that isn't.
pub fn canonical(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_uppercase();
    }
    if c.len_utf16() != 1 {
        return c;
    }
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(one), None) if one.len_utf16() == 1 && !one.is_ascii() => one,
        _ => c,
    }
}

/// How long `start` is at the start of `text`, compared as the `i` flag does, where `text` starts so.
pub fn starts_with_any_case(text: &str, start: &str) -> Option<usize> {
    let mut read = text.char_indices();
    let mut to = 0;
    for wanted in start.chars() {
        let (at, c) = read.next()?;
        if canonical(c) != canonical(wanted) {
            return None;
        }
        to = at + c.len_utf8();
    }
    Some(to)
}

/// `text.replace(found, replacement)` for what a match at the start of `text` found.
pub fn replace_start(
    text: &str,
    found: usize,
    groups: &[Option<&str>],
    replacement: &str,
) -> String {
    replace_between(
        "",
        slice(text, 0, found),
        from(text, found),
        groups,
        replacement,
    )
}

/// `text.replace(found, replacement)` for what was found between `before` and `after`: `$&`, `$1` and the like in the
/// replacement say what was found, as they do in JavaScript, which a folder's name with a `$` in it meets.
pub fn replace_between(
    before: &str,
    matched: &str,
    after: &str,
    groups: &[Option<&str>],
    replacement: &str,
) -> String {
    let mut out = String::with_capacity(before.len() + after.len() + replacement.len());
    out.push_str(before);
    let mut at = 0;
    while let Some(c) = char_at(replacement, at) {
        at += c.len_utf8();
        if c != '$' {
            out.push(c);
            continue;
        }
        let digit = |at: usize| {
            byte(replacement, at)
                .filter(u8::is_ascii_digit)
                .map(|digit| usize::from(digit - b'0'))
        };
        match byte(replacement, at) {
            Some(b'$') => {
                out.push('$');
                at += 1;
            }
            Some(b'&') => {
                out.push_str(matched);
                at += 1;
            }
            Some(b'`') => {
                out.push_str(before);
                at += 1;
            }
            Some(b'\'') => {
                out.push_str(after);
                at += 1;
            }
            Some(b'0'..=b'9') => {
                let one = digit(at).unwrap_or(0);
                let two = digit(at + 1).map(|next| one * 10 + next);
                let (number, digits) = match two {
                    Some(two) if (1..=groups.len()).contains(&two) => (two, 2),
                    _ => (one, 1),
                };
                if (1..=groups.len()).contains(&number) {
                    out.push_str(groups.get(number - 1).copied().flatten().unwrap_or(""));
                    at += digits;
                } else {
                    out.push('$');
                }
            }
            _ => out.push('$'),
        }
    }
    out.push_str(after);
    out
}

/// What JavaScript finds under a name every object has from `Object.prototype`, as text: a table written as an object
/// has a function under `constructor` and `toString` that no one put there. None for any other name.
pub fn inherited(name: &str) -> Option<&'static str> {
    Some(match name {
        "constructor" => "function Object() { [native code] }",
        "__defineGetter__" => "function __defineGetter__() { [native code] }",
        "__defineSetter__" => "function __defineSetter__() { [native code] }",
        "hasOwnProperty" => "function hasOwnProperty() { [native code] }",
        "__lookupGetter__" => "function __lookupGetter__() { [native code] }",
        "__lookupSetter__" => "function __lookupSetter__() { [native code] }",
        "isPrototypeOf" => "function isPrototypeOf() { [native code] }",
        "propertyIsEnumerable" => "function propertyIsEnumerable() { [native code] }",
        "toString" => "function toString() { [native code] }",
        "valueOf" => "function valueOf() { [native code] }",
        "toLocaleString" => "function toLocaleString() { [native code] }",
        "__proto__" => "[object Object]",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_trims_and_splits_as_javascript_does() {
        assert_eq!(len("a😀"), 3);
        assert_eq!(trim("\u{FEFF}\u{A0} x \u{3000}"), "x");
        // NEL is space to Rust, not to JavaScript.
        assert_eq!(trim("\u{85}x"), "\u{85}x");
        assert_eq!(split_spaces("  a \t\n b\u{85}c "), ["a", "b\u{85}c"]);
        assert_eq!(split_spaces(" "), [""]);
        assert_eq!(single_spaced(" a  b\n"), " a b ");
    }

    #[test]
    fn compares_case_as_the_i_flag_does() {
        assert_eq!(starts_with_any_case("/HOME/ADA/x", "/home/ada"), Some(9));
        // A Kelvin sign is no k, nor a long s an s, where the pattern has no `u`.
        assert_eq!(starts_with_any_case("\u{212A}", "k"), None);
        assert_eq!(starts_with_any_case("\u{17F}", "s"), None);
        assert_eq!(starts_with_any_case("ZOË", "zoë"), Some(4));
        // Its upper case is two letters, so it stands for itself.
        assert_eq!(starts_with_any_case("SS", "ß"), None);
    }

    #[test]
    fn replaces_with_what_was_found_where_the_replacement_says_so() {
        let groups = [Some("~"), None];
        assert_eq!(replace_start("~/x", 1, &groups, "/home/ada"), "/home/ada/x");
        assert_eq!(
            replace_start("~/x", 1, &groups, "$$ $& $1 $2 $3"),
            "$ ~ ~  $3/x"
        );
        assert_eq!(replace_start("~/x", 1, &groups, "a$'b$`c$"), "a/xbc$/x");
        assert_eq!(replace_start("~/x", 1, &groups, "$11 $01"), "~1 ~/x");
        assert_eq!(
            replace_between("a", "b", "c", &[], "[$`$&$'$1]"),
            "a[abc$1]c"
        );
    }

    #[test]
    fn slices_nothing_where_it_cannot() {
        assert_eq!(slice("añb", 0, 2), "");
        assert_eq!(slice("abc", 2, 1), "");
        assert_eq!(slice("abc", 1, 9), "bc");
        assert_eq!(from("abc", 4), "");
        assert_eq!(after_last("a/b", '/'), "b");
        assert_eq!(after_last_slash("a/b\\c"), "c");
    }
}
