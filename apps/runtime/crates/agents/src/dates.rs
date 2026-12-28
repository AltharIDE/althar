//! Times as agents write them, read as JavaScript's `Date.parse` reads the forms its standard names: a date, or a date and
//! a time with its offset, or with none, which is this computer's own time.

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
    let (at, zone) = if text.contains([':', 'T', 't']) {
        (text.parse::<DateTime>().ok()?, TimeZone::system())
    } else {
        let day = text.parse::<Date>().ok()?;
        (day.at(0, 0, 0, 0), TimeZone::UTC)
    };
    let at = zone.to_ambiguous_timestamp(at).compatible().ok()?;
    Some(at.as_millisecond())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_javascripts_standard_names() {
        let noon = Some(1_796_126_400_000);
        for text in [
            "2026-12-01T12:00:00Z",
            "2026-12-01T12:00:00.000Z",
            "2026-12-01T14:00:00+02:00",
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
