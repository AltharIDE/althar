//! What JavaScript does that the words' sentences rely on, done the same way: a number said in a template, toFixed and
//! Math.round's rounding, and strings measured and cut in UTF-16 code units, as JavaScript counts them. The generated
//! sentences call these where their TypeScript did the same.

use std::fmt;

/// The digits of a finite, positive number's shortest decimal, the one that reads back as it, and the power of ten
/// its first digit stands at: 1234.5 is `12345` and 3.
pub(crate) fn shortest(value: f64) -> (Vec<u8>, i32) {
    if value == 0.0 {
        return (vec![b'0'], 0);
    }
    // Rust's `{:e}` writes the shortest digits that round-trip, as JavaScript's Number::toString picks them.
    let written = format!("{value:e}");
    let (mantissa, exponent) = written.split_once('e').unwrap_or((&written, "0"));
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    (digits, exponent.parse().unwrap_or(0))
}

/// A number as a template literal says it: `${n}`, JavaScript's Number::toString.
#[derive(Clone, Copy, Debug)]
pub struct Num(pub f64);

impl fmt::Display for Num {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = self.0;
        if value.is_nan() {
            return f.write_str("NaN");
        }
        if value == 0.0 {
            return f.write_str("0");
        }
        if value.is_infinite() {
            return f.write_str(if value < 0.0 { "-Infinity" } else { "Infinity" });
        }
        if value < 0.0 {
            f.write_str("-")?;
        }
        let (digits, exponent) = shortest(value.abs());
        let digits = String::from_utf8(digits).unwrap_or_default();
        let k = digits.len() as i32;
        let n = exponent + 1;
        if k <= n && n <= 21 {
            write!(f, "{digits}{}", "0".repeat((n - k) as usize))
        } else if 0 < n && n <= 21 {
            write!(f, "{}.{}", &digits[..n as usize], &digits[n as usize..])
        } else if -6 < n && n <= 0 {
            write!(f, "0.{}{digits}", "0".repeat((-n) as usize))
        } else {
            let sign = if n - 1 < 0 { "-" } else { "+" };
            if k == 1 {
                write!(f, "{digits}e{sign}{}", (n - 1).abs())
            } else {
                write!(
                    f,
                    "{}.{}e{sign}{}",
                    &digits[..1],
                    &digits[1..],
                    (n - 1).abs()
                )
            }
        }
    }
}

/// Whether JavaScript reads a number as true: anything but zero and NaN.
pub(crate) fn truthy(value: f64) -> bool {
    value != 0.0 && !value.is_nan()
}

/// Math.round: to the nearest whole number, a half up, and -0 from -0.5 up to 0, which a locale writes as "-0".
pub(crate) fn round(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    if (-0.5..0.0).contains(&value) {
        return -0.0;
    }
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// Math.max of two: NaN where either is, and 0 above -0, where Rust's `max` may give either.
pub(crate) fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_positive() { a } else { b }
    } else {
        a.max(b)
    }
}

/// Math.min of two: NaN where either is, and -0 below 0.
// No sentence calls Math.min today; the generator writes a call to this where one does.
#[allow(dead_code)]
pub(crate) fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { a } else { b }
    } else {
        a.min(b)
    }
}

/// Number.prototype.toFixed: the number's exact value to `places` digits, a half rounded away from zero.
pub(crate) fn to_fixed(value: f64, places: f64) -> String {
    let places = places as usize;
    if value.is_nan() {
        return "NaN".into();
    }
    if value.abs() >= 1e21 {
        return Num(value).to_string();
    }
    let sign = if value < 0.0 { "-" } else { "" };
    // Every digit of the double, exactly: a double past its point has 1074 at most.
    let exact = format!("{:.1100}", value.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes().take(places)).collect();
    if fraction
        .as_bytes()
        .get(places)
        .is_some_and(|digit| *digit >= b'5')
    {
        let mut carry = true;
        for digit in digits.iter_mut().rev() {
            if *digit == b'9' {
                *digit = b'0';
            } else {
                *digit += 1;
                carry = false;
                break;
            }
        }
        if carry {
            digits.insert(0, b'1');
        }
    }
    let digits = String::from_utf8(digits).unwrap_or_default();
    let split = digits.len() - places;
    if places == 0 {
        format!("{sign}{digits}")
    } else {
        format!("{sign}{}.{}", &digits[..split], &digits[split..])
    }
}

/// A string's length as JavaScript counts it: in UTF-16 code units.
pub(crate) fn length(text: &str) -> f64 {
    text.encode_utf16().count() as f64
}

/// JavaScript's start and end of a slice of `length`: negative from the end, and held inside it.
fn bounds(length: usize, start: f64, end: Option<f64>) -> (usize, usize) {
    let at = |index: f64| -> usize {
        let index = if index.is_nan() { 0.0 } else { index.trunc() };
        if index < 0.0 {
            (length as f64 + index).max(0.0) as usize
        } else {
            index.min(length as f64) as usize
        }
    };
    let start = at(start);
    let end = end.map_or(length, at);
    (start, end.max(start))
}

/// String.prototype.slice, in UTF-16 code units.
pub(crate) fn slice(text: &str, start: f64, end: Option<f64>) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let (start, end) = bounds(units.len(), start, end);
    String::from_utf16_lossy(&units[start..end])
}

/// Array.prototype.slice, of a list.
pub(crate) fn slice_of<T>(list: &[T], start: f64, end: Option<f64>) -> &[T] {
    let (start, end) = bounds(list.len(), start, end);
    &list[start..end]
}

/// What an array pattern's rest takes: the list after its first `from`.
pub(crate) fn rest<T>(list: &[T], from: usize) -> &[T] {
    &list[from.min(list.len())..]
}

/// String.prototype.charAt: the code unit at an index, or nothing past the end.
pub(crate) fn char_at(text: &str, index: f64) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let index = if index.is_nan() { 0.0 } else { index.trunc() };
    if index < 0.0 || index >= units.len() as f64 {
        return String::new();
    }
    String::from_utf16_lossy(&units[index as usize..index as usize + 1])
}

/// An index into a list, as a list's element is read: none where JavaScript would read undefined.
pub(crate) fn index(index: f64) -> usize {
    if index >= 0.0 && index.fract() == 0.0 && index < usize::MAX as f64 {
        index as usize
    } else {
        usize::MAX
    }
}

/// What a template says of a value that may be missing: the value, or what JavaScript says of null or undefined.
pub(crate) struct Shown<T>(pub Option<T>, pub &'static str);

impl<T: fmt::Display> fmt::Display for Shown<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Some(value) => value.fmt(f),
            None => f.write_str(self.1),
        }
    }
}

/// A list's element at an index, as `list[i]` reads it: none past its end, or at an index that isn't whole.
pub(crate) fn get<T>(list: &[T], index: f64) -> Option<&T> {
    list.get(self::index(index))
}

/// Array.prototype.at: from the end where the index is negative.
pub(crate) fn at<T>(list: &[T], index: f64) -> Option<&T> {
    let index = if index.is_nan() { 0.0 } else { index.trunc() };
    let index = if index < 0.0 {
        list.len() as f64 + index
    } else {
        index
    };
    if index < 0.0 {
        None
    } else {
        list.get(index as usize)
    }
}

/// A list without its repeats, the first of each kept, as spreading a Set of it gives.
pub(crate) fn unique<T: PartialEq>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut kept = Vec::new();
    for item in items {
        if !kept.contains(&item) {
            kept.push(item);
        }
    }
    kept
}

/// String.prototype.indexOf, in UTF-16 code units: -1 where it isn't there.
pub(crate) fn index_of(text: &str, part: &str) -> f64 {
    text.find(part).map_or(-1.0, |at| length(&text[..at]))
}

/// String.prototype.lastIndexOf, in UTF-16 code units.
pub(crate) fn last_index_of(text: &str, part: &str) -> f64 {
    text.rfind(part).map_or(-1.0, |at| length(&text[..at]))
}

/// String.prototype.trim: what JavaScript calls white space and line ends, which isn't quite Unicode's.
pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

/// String.prototype.split by a string: by each code unit where it is empty.
pub(crate) fn split(text: &str, separator: &str) -> Vec<String> {
    if separator.is_empty() {
        // JavaScript splits into UTF-16 units, so a character outside the first plane comes apart: each half is the
        // replacement character, as `slice` makes it.
        return text
            .encode_utf16()
            .map(|unit| String::from_utf16_lossy(&[unit]))
            .collect();
    }
    text.split(separator).map(String::from).collect()
}

/// String.prototype.split with a limit: at most that many pieces, the limit read as an unsigned 32 bits, as JavaScript
/// reads it.
pub(crate) fn split_at_most(text: &str, separator: &str, limit: f64) -> Vec<String> {
    let mut pieces = split(text, separator);
    let limit = if limit.is_finite() {
        limit.trunc().rem_euclid(4_294_967_296.0)
    } else {
        0.0
    };
    pieces.truncate(limit as usize);
    pieces
}

/// String.prototype.replace by a string, or replaceAll where `all`: the first match or each, said as `substitute`
/// reads what replaces it. The pattern is never empty: the generator refuses one that is.
pub(crate) fn replace(text: &str, pattern: &str, by: &str, all: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (at, matched) in text.match_indices(pattern) {
        out.push_str(&text[last..at]);
        out.push_str(&substitute(
            by,
            matched,
            &text[..at],
            &text[at + matched.len()..],
        ));
        last = at + matched.len();
        if !all {
            break;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// `text.replace(/x$/, by)`, or `/x?$/` where `optional`: the end replaced, or `by` added where it is optional.
pub(crate) fn replace_end(text: &str, end: &str, optional: bool, by: &str) -> String {
    match text.strip_suffix(end) {
        Some(before) => format!("{before}{}", substitute(by, end, before, "")),
        None if optional => format!("{text}{}", substitute(by, "", text, "")),
        None => text.to_string(),
    }
}

/// What replaces a match, as `replace` reads its replacement even where it is a name it was given: `$$` is a dollar,
/// `$&` the match, `` $` `` and `$'` what comes before and after it; the rest is as written, `$1` too, as there are
/// no groups to number.
fn substitute(by: &str, matched: &str, before: &str, after: &str) -> String {
    if !by.contains('$') {
        return by.to_string();
    }
    let mut out = String::with_capacity(by.len());
    let mut chars = by.chars().peekable();
    while let Some(c) = chars.next() {
        let stands_for = match (c, chars.peek()) {
            ('$', Some('$')) => "$",
            ('$', Some('&')) => matched,
            ('$', Some('`')) => before,
            ('$', Some('\'')) => after,
            _ => {
                out.push(c);
                continue;
            }
        };
        out.push_str(stands_for);
        chars.next();
    }
    out
}

/// Array.prototype.join of a list with nulls in it, which it says as nothing.
pub(crate) fn join_some<S: AsRef<str>>(list: &[Option<S>], separator: &str) -> String {
    list.iter()
        .map(|each| each.as_ref().map_or("", AsRef::as_ref))
        .collect::<Vec<_>>()
        .join(separator)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_say_themselves_as_javascript_does() {
        let cases = [
            (1e21, "1e+21"),
            (1.5, "1.5"),
            (-0.0, "0"),
            (1e-7, "1e-7"),
            (123e-20, "1.23e-18"),
            (0.1 + 0.2, "0.30000000000000004"),
            (100.0, "100"),
            (9007199254740992.0, "9007199254740992"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (5e-324, "5e-324"),
            (0.000001, "0.000001"),
            (-21.0, "-21"),
            (f64::INFINITY, "Infinity"),
        ];
        for (value, said) in cases {
            assert_eq!(Num(value).to_string(), said);
        }
    }

    #[test]
    fn to_fixed_rounds_the_exact_value() {
        let cases = [
            (0.25, 1.0, "0.3"),
            (2.5, 0.0, "3"),
            (1.45, 1.0, "1.4"),
            (1.005, 2.0, "1.00"),
            (8.345, 2.0, "8.35"),
            (0.05, 1.0, "0.1"),
            (-1.5, 0.0, "-2"),
            (-0.0001, 2.0, "-0.00"),
            (-0.0, 1.0, "0.0"),
            (1e21, 1.0, "1e+21"),
            (0.000001, 7.0, "0.0000010"),
            (9.96, 1.0, "10.0"),
        ];
        for (value, places, said) in cases {
            assert_eq!(to_fixed(value, places), said, "{value}");
        }
    }

    #[test]
    fn math_rounds_halves_up() {
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(round(2.5), 3.0);
        assert!(round(-0.4).is_sign_negative() && round(-0.4) == 0.0);
        assert_eq!(round(0.49999999999999994), 0.0);
    }

    #[test]
    fn strings_count_in_utf16() {
        assert_eq!(length("Résumé 😀"), 9.0);
        assert_eq!(slice("a/b/c.ts", 2.0, None), "b/c.ts");
        assert_eq!(slice("abc", -2.0, Some(-1.0)), "b");
        assert_eq!(char_at("ünï", 1.0), "n");
        assert_eq!(index_of("😀a", "a"), 2.0);
        assert_eq!(trim(" \u{feff}a\u{85} "), "a\u{85}");
        assert_eq!(split("", ","), vec![""]);
        assert_eq!(split_at_most("a/b/c", "/", 1.0), vec!["a"]);
        assert!(split_at_most("a/b/c", "/", 0.0).is_empty());
        assert_eq!(split_at_most("a/b", "/", -1.0), vec!["a", "b"]);
        assert_eq!(replace("a-b-c", "-", "", false), "ab-c");
        assert_eq!(replace("a-b-c", "-", "", true), "abc");
        assert_eq!(
            replace("on this Mac", "this Mac", "[$&|$`|$'|$$|$1|$]", true),
            "on [this Mac|on ||$|$1|$]"
        );
        assert_eq!(replace_end("Done", ".", true, "."), "Done.");
        assert_eq!(replace_end("Done.", ".", true, "$&!"), "Done.!");
        assert!(split("", "").is_empty());
    }
}
