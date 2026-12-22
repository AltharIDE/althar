//! What JavaScript does that the words' sentences rely on, done the same way: a number said in a template, toFixed and
//! Math.round's rounding, and strings measured and cut in UTF-16 code units, as JavaScript counts them. The generated
//! sentences call these where their TypeScript did the same.

use std::borrow::Cow;
use std::fmt;

use crate::Part;

/// The digits of a finite, positive number's shortest decimal, the one that reads back as it, and the power of ten
/// its first digit stands at: 1234.5 is `12345` and 3. Of two shortest that read back as it, the one nearer its exact
/// value, as JavaScript's Number::toString picks it (ryu-js; Rust's own `{:e}` can take the other).
pub(crate) fn shortest(value: f64) -> (Vec<u8>, i32) {
    if value == 0.0 {
        return (vec![b'0'], 0);
    }
    let mut buffer = ryu_js::Buffer::new();
    let written = buffer.format_finite(value);
    let (mantissa, exponent) = written.split_once('e').unwrap_or((written, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    // Where the point is among the mantissa's digits, then the digits without the zeros before the first.
    let point = mantissa.find('.').unwrap_or(mantissa.len()) as i32;
    let all: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    let zeros = all.iter().take_while(|digit| **digit == b'0').count();
    let mut digits = all[zeros..].to_vec();
    while digits.len() > 1 && digits.last() == Some(&b'0') {
        digits.pop();
    }
    (digits, exponent + point - 1 - zeros as i32)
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
        f.write_str(ryu_js::Buffer::new().format_finite(value))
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

/// Where a half of a character cut in two is held, as JavaScript holds one, which Rust's strings can't: the last 2048
/// code points there are, of the private use plane no font draws, one for each half (`U+D800` is `U+10F800`). `units`
/// reads one as the half again, and `whole` joins two halves side by side again, as JavaScript's string does.
const HALVES: u32 = 0x10_F800;

/// The text as JavaScript's code units, a half held alone (`HALVES`) as that half.
fn units(text: &str) -> Vec<u16> {
    let mut units = Vec::with_capacity(text.len());
    for c in text.chars() {
        match (c as u32).checked_sub(HALVES) {
            Some(half) => units.push(0xD800 + half as u16),
            None => units.extend_from_slice(c.encode_utf16(&mut [0; 2])),
        }
    }
    units
}

/// Code units as text: a pair the character, and a half alone held as `HALVES` says.
fn text_of(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied())
        .map(|unit| {
            unit.unwrap_or_else(|alone| {
                char::from_u32(HALVES + u32::from(alone.unpaired_surrogate() - 0xD800))
                    .unwrap_or('\u{fffd}')
            })
        })
        .collect()
}

/// Words as a sentence shows them: two halves of a character side by side the character again, as JavaScript joins
/// them where it puts a string cut in two together again, and a half alone the replacement character, as a JavaScript
/// string with one is shown.
pub(crate) fn whole(text: String) -> String {
    // A half held is four bytes from 0xF4 on, as every code point of the last plane is: most words have none.
    if !text.as_bytes().contains(&0xF4) || !text.chars().any(|c| c as u32 >= HALVES) {
        return text;
    }
    char::decode_utf16(units(&text))
        .map(|unit| unit.unwrap_or('\u{fffd}'))
        .collect()
}

/// What a sentence gives back, its words as shown (`whole`): each sentence's method gives them so, whatever cut them.
pub(crate) trait Whole {
    fn whole(self) -> Self;
}

impl Whole for String {
    fn whole(self) -> Self {
        crate::pseudo::said(whole(self))
    }
}

impl<T: Whole> Whole for Option<T> {
    fn whole(self) -> Self {
        self.map(Whole::whole)
    }
}

impl<T: Whole> Whole for Vec<T> {
    fn whole(self) -> Self {
        self.into_iter().map(Whole::whole).collect()
    }
}

impl<A: Whole, B: Whole> Whole for (A, B) {
    fn whole(self) -> Self {
        (self.0.whole(), self.1.whole())
    }
}

/// A piece of a sentence: its words as shown, each piece apart, as a JavaScript text node is shown apart.
impl<T> Whole for Part<T> {
    fn whole(self) -> Self {
        match self {
            Part::Words(Cow::Owned(words)) => {
                Part::Words(Cow::Owned(crate::pseudo::said(whole(words))))
            }
            #[cfg(feature = "pseudo")]
            Part::Words(Cow::Borrowed(words)) => {
                Part::Words(Cow::Owned(crate::pseudo::said(words.to_owned())))
            }
            other => other,
        }
    }
}

/// A string's length as JavaScript counts it: in UTF-16 code units.
pub(crate) fn length(text: &str) -> f64 {
    units(text).len() as f64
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

/// String.prototype.slice, in UTF-16 code units: a character cut in two leaves each half held (`HALVES`).
pub(crate) fn slice(text: &str, start: f64, end: Option<f64>) -> String {
    let units = units(text);
    let (start, end) = bounds(units.len(), start, end);
    text_of(&units[start..end])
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

/// String.prototype.charAt: the code unit at an index, a half held (`HALVES`), or nothing past the end.
pub(crate) fn char_at(text: &str, index: f64) -> String {
    let units = units(text);
    let index = if index.is_nan() { 0.0 } else { index.trunc() };
    if index < 0.0 || index >= units.len() as f64 {
        return String::new();
    }
    text_of(&units[index as usize..index as usize + 1])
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
        // JavaScript splits into UTF-16 units, so a character outside the first plane comes apart: each half is held,
        // as `slice` holds it.
        return units(text).iter().map(|unit| text_of(&[*unit])).collect();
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
    fn a_character_cut_in_two_comes_together_again_as_in_javascript() {
        let first = format!(
            "{}{}",
            char_at("😀 first", 0.0).to_uppercase(),
            slice("😀 first", 1.0, None)
        );
        assert_eq!(whole(first), "😀 first");
        assert_eq!(length(&char_at("😀", 0.0)), 1.0);
        assert_eq!(length(&slice("a😀b", 2.0, None)), 2.0);
        assert_eq!(whole(slice("😀", 0.0, Some(1.0))), "\u{fffd}");
        assert_eq!(whole(split("a😀", "").join(" ")), "a \u{fffd} \u{fffd}");
        assert_eq!(whole(split("a😀", "").concat()), "a😀");
        assert_eq!(index_of(&slice("😀a", 1.0, None), "a"), 1.0);
    }

    #[test]
    fn numbers_take_the_nearer_of_two_shortest_as_javascript_does() {
        // Bun's String(x) for each: Rust's own shortest gives the digit after for these.
        let cases = [
            (0x430b_fd05_57ee_2ac2, "984752970384728.2"),
            (0xc308_25ab_d8b0_c5aa, "-849602430769333.2"),
            (0xc317_6646_9893_1595, "-1646594464466277.2"),
        ];
        for (bits, said) in cases {
            assert_eq!(Num(f64::from_bits(bits)).to_string(), said);
        }
        assert_eq!(shortest(1234.5), (b"12345".to_vec(), 3));
        assert_eq!(shortest(1e21), (b"1".to_vec(), 21));
        assert_eq!(shortest(1.5e-7), (b"15".to_vec(), -7));
        assert_eq!(shortest(0.000001), (b"1".to_vec(), -6));
        assert_eq!(shortest(100.0), (b"1".to_vec(), 2));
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
