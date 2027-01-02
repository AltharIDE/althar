//! Times as services write them, read as JavaScript's `Date.parse` reads the forms its standard names: a date, or a date and
//! a time with its offset, or with none, which is this computer's own time; or as `toUTCString` writes one, which is how
//! HTTP does.

use althar_kit::clock::iso_of_millis;
use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

/// `Date.parse(text)`, in milliseconds: none for what isn't a time, or is one written in a way only V8 reads.
pub fn date_parse(text: &str) -> Option<i64> {
    let text = text.trim();
    // A zone's name in brackets is jiff's own, and nothing to JavaScript.
    if text.contains('[') || !text.is_ascii() {
        return None;
    }
    if let Ok(at) = text.parse::<Timestamp>() {
        return Some(at.as_millisecond());
    }
    if let Ok(at) = jiff::fmt::rfc2822::parse(text) {
        return Some(at.timestamp().as_millisecond());
    }
    let (at, zone) = if text.contains([':', 'T', 't']) {
        (text.parse::<DateTime>().ok()?, TimeZone::system())
    } else {
        let day = text.parse::<Date>().ok()?;
        (day.at(0, 0, 0, 0), TimeZone::UTC)
    };
    let at = zone.to_ambiguous_timestamp(at).compatible().ok()?;
    Some(at.as_millisecond())
}

/// `new Date(at).toISOString()`: none past the times JavaScript has.
pub fn iso(at: i64) -> Option<String> {
    /// A hundred million days either side of the epoch.
    const FURTHEST: i64 = 8_640_000_000_000_000;
    if !(-FURTHEST..=FURTHEST).contains(&at) {
        return None;
    }
    let text = iso_of_millis(at);
    // A year of five digits or more has its sign and six.
    let year = text.find('-').unwrap_or_default();
    Some(if year > 4 {
        format!("+{text:0>width$}", width = text.len() + 6 - year)
    } else {
        text
    })
}

/// The day of a time `iso` wrote, in UTC: none in a year not of four digits, which no day is written with.
pub fn day_in(at: &str) -> Option<String> {
    let day = at.get(..10)?;
    let shaped = day.bytes().enumerate().all(|(index, byte)| match index {
        4 | 7 => byte == b'-',
        _ => byte.is_ascii_digit(),
    });
    shaped.then(|| day.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_time_as_javascript_does() {
        assert_eq!(iso(0).as_deref(), Some("1970-01-01T00:00:00.000Z"));
        assert_eq!(
            iso(8_640_000_000_000_000).as_deref(),
            Some("+275760-09-13T00:00:00.000Z")
        );
        assert_eq!(iso(8_640_000_000_000_001), None);
        assert_eq!(iso(i64::MAX), None);
    }

    #[test]
    fn has_the_day_of_a_time_with_four_digits_to_its_year() {
        let day = |at: i64| day_in(&iso(at)?);
        assert_eq!(day(0).as_deref(), Some("1970-01-01"));
        assert_eq!(day(1_000_000_000_000_000), None);
    }

    #[test]
    fn reads_what_javascripts_standard_names() {
        let noon = Some(1_796_126_400_000);
        for text in [
            "2026-12-01T12:00:00Z",
            "2026-12-01T12:00:00.000Z",
            "2026-12-01T14:00:00+02:00",
            "Tue, 01 Dec 2026 12:00:00 GMT",
        ] {
            assert_eq!(date_parse(text), noon, "{text}");
        }
        assert_eq!(date_parse("2026-12-01"), Some(1_796_083_200_000));
        assert_eq!(
            date_parse("2026-12-01T12:00:00.5Z"),
            Some(1_796_126_400_500)
        );
        for text in ["", "soon", "12", "2026-13-01T00:00:00Z"] {
            assert_eq!(date_parse(text), None, "{text}");
        }
    }
}
