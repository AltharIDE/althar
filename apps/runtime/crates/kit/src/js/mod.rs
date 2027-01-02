//! JavaScript's rules, where what the TypeScript kept or shows was made by them and the same must come of it here: text
//! measured in UTF-16, what `trim` takes as space, how a time reads and how two texts order. Each does what its
//! JavaScript namesake does over what it is given here, as its comment bounds it, and no more.

mod decoder;
pub mod given;
pub mod pattern;

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::sync::LazyLock;

use icu_collator::options::CollatorOptions;
use icu_collator::{Collator, CollatorBorrowed};

pub use decoder::Decoder;
pub use pattern::{Pattern, patterns};

patterns! {
    /// A terminal's codes, as Node's `util` finds them: its colours, links and moves.
    TERMINAL_CODES = new(r"[\u{1B}\u{9B}][[\]()#;?]*(?:(?:(?:(?:;[-a-zA-Z\d\/#&.:=?%@~_]+)*|[a-zA-Z\d]+(?:;[-a-zA-Z\d\/#&.:=?%@~_]*)*)?(?:\u{7}|\u{1B}\u{5C}|\u{9C}))|(?:(?:\d{1,4}(?:;\d{0,4})*)?[\dA-PR-TZcf-nq-uy=><~]))");
}

/// How long JavaScript says a text is: in UTF-16 units.
pub fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `text.slice(0, end)`. Where that would cut a character of two units in half, JavaScript keeps the half, and the wire's
/// JSON carries it escaped; Rust's text can't hold it, so the replacement character, as a screen shows it, stands here.
pub fn slice_to(text: &str, end: usize) -> String {
    let mut taken = String::new();
    let mut units = 0;
    for character in text.chars() {
        let next = units + character.len_utf16();
        if next > end {
            if units < end {
                taken.push(char::REPLACEMENT_CHARACTER);
            }
            break;
        }
        taken.push(character);
        units = next;
    }
    taken
}

/// `text.slice(from, to)`, both counted from its start in UTF-16 units; a character it cuts in half reads as in
/// [`slice_to`].
pub fn slice(text: &str, from: usize, to: usize) -> String {
    let units = text.encode_utf16();
    let taken: Vec<u16> = units.skip(from).take(to.saturating_sub(from)).collect();
    String::from_utf16_lossy(&taken)
}

/// `text.slice(-units)`: its last units.
pub fn slice_last(text: &str, units: usize) -> String {
    let all = length(text);
    slice(text, all.saturating_sub(units), all)
}

/// What JavaScript takes as white space: its white space and line terminators (`\s`, `trim`).
pub fn is_space(character: char) -> bool {
    matches!(
        character,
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

/// `text.trimEnd()`.
pub fn trim_end(text: &str) -> &str {
    text.trim_end_matches(is_space)
}

/// `a.localeCompare(b)` between two times as Althar writes them, or two ids: of one shape, digits and lower-case letters
/// with the same punctuation in the same places, which every locale orders as their bytes do. Not for words a person
/// wrote, whose order is their language's.
pub fn compare_plain(a: &str, b: &str) -> Ordering {
    a.cmp(b)
}

/// How `toSorted()` orders two texts: by their UTF-16 units.
pub fn by_units(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// How `a.localeCompare(b)` orders two texts: by ICU's root order, which is English's. The TypeScript goes by the
/// computer's language, whose order of the letters names are written in is nearly always the same.
pub fn by_language(a: &str, b: &str) -> Ordering {
    static COLLATOR: LazyLock<Option<CollatorBorrowed<'static>>> =
        LazyLock::new(|| Collator::try_new(Default::default(), CollatorOptions::default()).ok());
    match &*COLLATOR {
        Some(collator) => collator.compare(a, b),
        // Its data is compiled in, so there is always one; by their units otherwise.
        None => by_units(a, b),
    }
}

/// `stripVTControlCharacters(text)`, Node's: a terminal's codes gone, and all else as it is.
pub fn without_terminal_codes(text: &str) -> String {
    TERMINAL_CODES.replace_all(text, "")
}

/// A whole number as English writes it, with a comma at each thousand.
pub fn in_thousands(number: usize) -> String {
    let digits = number.to_string();
    let mut written = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            written.push(',');
        }
        written.push(digit);
    }
    written
}

/// `number.toFixed(1)`, of none below nothing: one just between two tenths goes up, where `{:.1}` goes to the even one.
pub fn to_tenth(number: f64) -> String {
    // Only an odd quarter lies exactly between two tenths in binary; anything else rounds the same everywhere.
    if (number * 4.0) % 2.0 == 1.0 {
        return format!("{:.1}", number + 0.01);
    }
    format!("{number:.1}")
}

/// `encodeURIComponent(text)`.
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => out.push(char::from(byte)),
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(char::from(byte));
            }
            // Writing to a text can't fail.
            _ => drop(write!(out, "%{byte:02X}")),
        }
    }
    out
}

/// `Date.parse(text)` of a time as Althar writes them (`2026-11-01T10:00:00.000Z`), in milliseconds; none where it is
/// written any other way, which `Date.parse` may read and this doesn't.
pub fn date_parse(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    let shape = b"0000-00-00T00:00:00.000Z";
    let shaped = bytes.len() == shape.len()
        && bytes.iter().zip(shape).all(|(byte, like)| match like {
            b'0' => byte.is_ascii_digit(),
            _ => byte == like,
        });
    if !shaped {
        return None;
    }
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second, milli) = (
        number(11, 13)?,
        number(14, 16)?,
        number(17, 19)?,
        number(20, 23)?,
    );
    if !(1..=12).contains(&month) || !(1..=days_in(year, month)).contains(&day) {
        return None;
    }
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(((days(year, month, day) * 24 + hour) * 60 + minute) * 60_000 + second * 1000 + milli)
}

fn days_in(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 1970-01-01 to a date of the Gregorian calendar.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_and_cuts_text_in_utf16() {
        assert_eq!(length("a😀é"), 4);
        assert_eq!(slice_to("a😀é", 4), "a😀é");
        assert_eq!(slice_to("a😀é", 3), "a😀");
        assert_eq!(slice_to("a😀é", 2), "a\u{FFFD}");
        assert_eq!(slice_to("abc", 0), "");
    }

    #[test]
    fn trims_what_javascript_trims() {
        assert_eq!(trim("\u{FEFF}\u{A0} said \u{3000}\n"), "said");
        // NEL is space to Rust, not to JavaScript.
        assert_eq!(trim("\u{85}x"), "\u{85}x");
    }

    #[test]
    fn says_a_tenth_as_to_fixed_says_it() {
        for (number, said) in [
            (0.25, "0.3"),
            (0.75, "0.8"),
            (1.25, "1.3"),
            (2.0, "2.0"),
            (2.5, "2.5"),
            (1.05, "1.1"),
            (1.15, "1.1"),
            (9.96, "10.0"),
        ] {
            assert_eq!(to_tenth(number), said);
        }
    }

    #[test]
    fn reads_a_time_as_date_parse_does() {
        assert_eq!(date_parse("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(
            date_parse("2026-11-01T10:00:00.000Z"),
            Some(1_793_527_200_000)
        );
        assert_eq!(
            date_parse("2024-02-29T23:59:59.999Z"),
            Some(1_709_251_199_999)
        );
        assert_eq!(
            date_parse("0001-01-01T00:00:00.000Z"),
            Some(-62_135_596_800_000)
        );
        for not in [
            "",
            "2026-11-01",
            "2026-13-01T10:00:00.000Z",
            "2026-02-29T10:00:00.000Z",
            "2026-11-01T24:00:00.001Z",
            "2026-11-01T10:00:00.000+",
        ] {
            assert_eq!(date_parse(not), None, "{not}");
        }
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
