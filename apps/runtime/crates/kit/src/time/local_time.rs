//! The person's local date, time and zone, as a lead and the coordinator are told them (packages/runtime/src/kit/time/
//! localTime.ts; DEV-245), from the computer's own clock and zone, so "today" is the person's and never UTC's. Each is
//! told once, in its brief, which stays the same for the session's life and so in the prompt cache, and again only with
//! the first turn after a long gap or a new day: a line in that turn's message, after all that is cached, rather than in
//! every turn.

use std::time::Duration;

use super::slots::{Zone, local_of};

/// How long a session sits between turns before it is told the time again: four hours. A meeting or lunch leaves the
/// time it was told off by little, and the day the same; past a few hours, as over an evening or a night, "this morning"
/// and "today" go wrong. A new day or zone tells it again however short the gap, as at midnight.
pub const TIME_AGAIN_AFTER: Duration = Duration::from_secs(4 * 60 * 60);

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// An instant's local date and time in a zone, in words: `Wednesday 18 November 2026, 09:05, Europe/Budapest`.
pub fn local_time_words(at: i64, zone: &Zone) -> String {
    let local = local_of(at, zone).datetime();
    let weekday = usize::try_from(local.weekday().to_monday_zero_offset()).unwrap_or(0);
    let month = usize::try_from(local.month() - 1).unwrap_or(0);
    format!(
        "{} {} {} {}, {:02}:{:02}, {}",
        WEEKDAYS[weekday % 7],
        local.day(),
        MONTHS[month % 12],
        local.year(),
        local.hour(),
        local.minute(),
        zone.name()
    )
}

/// A brief's line of the person's local date, time and zone.
pub fn time_line(at: i64, zone: &Zone) -> String {
    format!(
        "On the person's computer it is {}: their local date, time and time zone as this session starts. Go by it for \
         \"today\", \"tomorrow\" and any date or time you write, rather than UTC; Althar tells you again when you come \
         back to this conversation after a long while.",
        local_time_words(at, zone)
    )
}

/// What a session is told first in a turn after a long gap or a new day.
pub fn time_again_line(at: i64, zone: &Zone) -> String {
    format!(
        "(It is now {} on the person's computer.)",
        local_time_words(at, zone)
    )
}

/// When, in milliseconds since the epoch, and in which zone, by its name, a session was last told the time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeTold {
    /// When it was told.
    pub at: i64,
    /// The zone it was told in, by its name.
    pub zone: String,
}

/// Whether a session is told the time again as its turn begins: it never was (since a compaction, say), its zone or
/// local day has changed since, or its last turn ended at least `TIME_AGAIN_AFTER` ago.
pub fn time_again(told: Option<&TimeTold>, last_ended: Option<i64>, now: i64, zone: &Zone) -> bool {
    let Some(told) = told else {
        return true;
    };
    let gap = i64::try_from(TIME_AGAIN_AFTER.as_millis()).unwrap_or(i64::MAX);
    told.zone != zone.name()
        || local_of(told.at, zone).date() != local_of(now, zone).date()
        || last_ended.is_some_and(|ended| now - ended >= gap)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instant, from a UTC time written as ISO 8601 with its Z.
    fn utc(text: &str) -> i64 {
        text.parse::<jiff::Timestamp>()
            .expect("an instant")
            .as_millisecond()
    }

    fn zone(name: &str) -> Zone {
        Zone::named(name)
    }

    #[test]
    fn says_the_date_time_and_zone_the_person_reads_in_the_zone_given() {
        let at = utc("2025-11-19T08:05:00Z");
        assert_eq!(
            local_time_words(at, &zone("Europe/Budapest")),
            "Wednesday 19 November 2025, 09:05, Europe/Budapest"
        );
        // East of the date line the day turns sooner; far west, the same instant is only just the day.
        assert_eq!(
            local_time_words(at, &zone("Pacific/Kiritimati")),
            "Wednesday 19 November 2025, 22:05, Pacific/Kiritimati"
        );
        assert_eq!(
            local_time_words(utc("2025-11-19T12:30:00Z"), &zone("Pacific/Kiritimati")),
            "Thursday 20 November 2025, 02:30, Pacific/Kiritimati"
        );
        assert_eq!(
            local_time_words(at, &zone("America/Los_Angeles")),
            "Wednesday 19 November 2025, 00:05, America/Los_Angeles"
        );
        assert_eq!(
            local_time_words(at, &zone("UTC")),
            "Wednesday 19 November 2025, 08:05, UTC"
        );
        assert_eq!(
            time_again_line(at, &zone("UTC")),
            "(It is now Wednesday 19 November 2025, 08:05, UTC on the person's computer.)"
        );
        assert!(time_line(at, &zone("UTC")).starts_with(
            "On the person's computer it is Wednesday 19 November 2025, 08:05, UTC: their local date"
        ));
    }

    #[test]
    fn is_told_again_after_a_long_gap_a_new_day_or_zone_or_a_compaction_and_not_every_turn() {
        let hours = i64::try_from(TIME_AGAIN_AFTER.as_millis()).unwrap();
        let budapest = zone("Europe/Budapest");
        let at = utc("2025-11-19T08:05:00Z");
        let told = TimeTold {
            at,
            zone: "Europe/Budapest".to_owned(),
        };
        // Never told, as since a compaction.
        assert!(time_again(None, Some(at), at + 60_000, &budapest));
        // A turn soon after the last, the same day: nothing again.
        assert!(!time_again(
            Some(&told),
            Some(at + 60_000),
            at + 2 * 60_000,
            &budapest
        ));
        assert!(!time_again(
            Some(&told),
            Some(at),
            at + hours - 1,
            &budapest
        ));
        // Its last turn ended the gap ago or more.
        assert!(time_again(Some(&told), Some(at), at + hours, &budapest));
        // Past midnight however short the gap: 23:50 told, 00:10 the next day.
        let late = utc("2025-11-19T22:50:00Z");
        let told_late = TimeTold {
            at: late,
            zone: "Europe/Budapest".to_owned(),
        };
        assert!(time_again(
            Some(&told_late),
            Some(late),
            late + 20 * 60_000,
            &budapest
        ));
        // The computer moved zones.
        assert!(time_again(
            Some(&told),
            Some(at),
            at + 60_000,
            &zone("America/New_York")
        ));
    }
}
