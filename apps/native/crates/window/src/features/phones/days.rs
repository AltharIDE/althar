//! When a device paired, in words (`features/phones/days.ts`): Today, Yesterday, or the day.

use althar_words::words;
use jiff::{Timestamp, ToSpan as _, tz::TimeZone};

/// When something was made, as today's or yesterday's in `zone`, else its day and month.
pub fn paired_words_in(created_at: &str, now: Timestamp, zone: &TimeZone) -> String {
    let text = &words().app.connections.pairing;
    let Ok(at) = created_at.parse::<Timestamp>() else {
        return String::new();
    };
    let (made, today) = (
        at.to_zoned_datetime(zone.clone()).date(),
        now.to_zoned_datetime(zone.clone()).date(),
    );
    if made == today {
        return text.today.to_owned();
    }
    if Some(made) == today.checked_sub(1.day()).ok() {
        return text.yesterday.to_owned();
    }
    made.strftime("%-d %b").to_string()
}

pub fn paired_words(created_at: &str, now: Timestamp) -> String {
    paired_words_in(created_at, now, &TimeZone::system())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_today_yesterday_then_the_day() {
        let now: Timestamp = "2026-10-15T01:00:00Z".parse().unwrap();
        let said = |at: &str| paired_words_in(at, now, &TimeZone::UTC);
        assert_eq!(said("2026-10-15T00:10:00Z"), "Today");
        assert_eq!(said("2026-10-14T00:10:00Z"), "Yesterday");
        assert_eq!(said("2026-10-12T09:00:00Z"), "12 Oct");
        assert_eq!(said("never"), "");
    }
}
