//! When a limit resets, from the forms agents say it in.

use althar_kit::js::is_space;
use althar_kit::js::patterns;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::dates::{self, date_parse};

/// What a failure's words are read against: the time, and this computer's zone, which a clock named with no zone of its
/// own is in.
#[derive(Clone, Debug)]
pub struct Now {
    /// The time, in ms since the epoch.
    pub at: i64,
    /// This computer's zone.
    pub here: TimeZone,
}

impl Now {
    /// This time, on this computer.
    pub fn at(at: i64) -> Self {
        let here = TimeZone::system();
        Self { at, here }
    }
}

patterns! {
    IN_MS = any_case(r"^ms$");
    IN_DAYS = any_case(r"^(?:d|days?)$");
    IN_HOURS = any_case(r"^(?:h|hours?|hrs?)$");
    IN_MINUTES = any_case(r"^(?:m|minutes?|mins?)$");
    IN_SECONDS = any_case(r"^(?:s|seconds?|secs?)$");
    /// Claude Code's old usage-limit message, `…|1759075200`.
    EPOCH = new(r"\|(\d{10})\b");
    ISO = new(r"\b(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2}))\b");
    SOON = any_case(r"(?:try again|resets?|retry) in under a minute");
    RELATIVE = any_case(r"(?:try again|resets?|retry) (?:in|after)\s+((?:\d+(?:\.\d+)?\s*[a-z]+[\s,]*(?:and\s+)?)+)");
    /// Qwen Code's day, month first, always in UTC.
    MONTH_DAY = any_case(r"reset at (\d{2})-(\d{2}) (\d{2}):(\d{2})(?::(\d{2}))? UTC");
    CLOCK = any_case(r"(?:try again at|resets? at|resets|reset on|refresh(?:es|ed)? on)\s+(?:([a-z]{3,9})\.? (\d{1,2})(?:st|nd|rd|th)?,?\s*(\d{4})?\s*(?:at\s+)?)?(?:(\d{1,2})(?::(\d{2}))?\s*([ap])\.?m\.?)?\s*(?:\(([a-z_]+(?:\/[a-z_+-]+)+)\)|\b(UTC|GMT|[PMCE][SD]T)\b)?");
}

/// How many ms a unit's name says.
fn unit(name: &str) -> Option<f64> {
    [
        (&IN_MS, 1.0),
        (&IN_DAYS, 86_400_000.0),
        (&IN_HOURS, 3_600_000.0),
        (&IN_MINUTES, 60_000.0),
        (&IN_SECONDS, 1000.0),
    ]
    .into_iter()
    .find_map(|(named, scale)| named.test(name).then_some(scale))
}

/// Splits a text where its characters stop being these.
fn taken(text: &str, are: impl Fn(char) -> bool) -> (&str, &str) {
    let end = text.find(|c| !are(c)).unwrap_or(text.len());
    text.split_at(end)
}

/// A length of time as agents write it, "3 hours 20 minutes", "19h14m47s", "68940s", "34.07s", "900ms", in ms: a number
/// and the word after it at a time.
fn length_of(text: &str) -> Option<f64> {
    let digit = |c: char| c.is_ascii_digit();
    let mut total = None;
    let mut rest = text;
    while let Some(start) = rest.find(digit) {
        let from = &rest[start..];
        let (whole, mut after) = taken(from, digit);
        let mut length = whole.len();
        if let Some(fraction) = after.strip_prefix('.')
            && fraction.starts_with(digit)
        {
            let (digits, past) = taken(fraction, digit);
            length += 1 + digits.len();
            after = past;
        }
        let amount: f64 = from[..length].parse().unwrap_or(f64::INFINITY);
        let (_, word) = taken(after, is_space);
        let (word, past) = taken(word, |c| c.is_ascii_alphabetic());
        rest = after;
        if let Some(scale) = unit(word) {
            total = Some(total.unwrap_or(0.0) + amount * scale);
            rest = past;
        }
    }
    total
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// The fixed zones agents name by their letters (Gemini's "3:05 PM PDT"), in hours from UTC.
fn hours_of(letters: &str) -> Option<i64> {
    Some(match letters.to_ascii_uppercase().as_str() {
        "UTC" | "GMT" => 0,
        "PST" => -8,
        "PDT" | "MST" => -7,
        "MDT" | "CST" => -6,
        "CDT" | "EST" => -5,
        "EDT" => -4,
        _ => return None,
    })
}

/// Whose clock a time is on.
enum Zone<'a> {
    /// This computer's.
    Here,
    /// So many hours from UTC.
    Hours(i64),
    /// A place's, by its IANA name.
    Named(&'a str),
}

/// How far a zone is ahead of UTC at an instant, in ms.
fn ahead(zone: &TimeZone, at: i64) -> Option<i64> {
    let at = Timestamp::from_millisecond(at).ok()?;
    Some(i64::from(zone.to_offset(at).seconds()) * 1000)
}

/// A day on a calendar: its month counted from 0, its day past the month's end the next month's.
#[derive(Clone, Copy)]
struct Day {
    year: i64,
    month: i64,
    day: i64,
}

/// A time of day.
#[derive(Clone, Copy, Default)]
struct Time {
    hour: i64,
    minute: i64,
    second: i64,
}

/// `Date.UTC(…)`.
fn utc(day: Day, time: Time) -> i64 {
    // A year of two digits is the last century's to JavaScript.
    let year = if (0..100).contains(&day.year) {
        1900 + day.year
    } else {
        day.year
    };
    // Days since the epoch of a month's first (Howard Hinnant's `days_from_civil`).
    let years = if day.month < 2 { year - 1 } else { year };
    let of_era = years.rem_euclid(400);
    let of_year = (153 * ((day.month + 10) % 12) + 2) / 5;
    let days = years.div_euclid(400) * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year
        - 719_468
        + day.day
        - 1;
    ((days * 24 + time.hour) * 60 + time.minute) * 60_000 + time.second * 1000
}

/// A wall clock's day and time in a zone, as an instant: none for a zone this computer doesn't know.
fn instant(day: Day, time: Time, zone: &Zone, here: &TimeZone) -> Option<i64> {
    let utc = utc(day, time);
    match zone {
        Zone::Hours(hours) => Some(utc - hours * 3_600_000),
        Zone::Here => {
            let wall = TimeZone::UTC.to_datetime(Timestamp::from_millisecond(utc).ok()?);
            let at = here.to_ambiguous_timestamp(wall).compatible().ok()?;
            Some(at.as_millisecond())
        }
        Zone::Named(name) => {
            let zone = TimeZone::get(name).ok()?;
            let first = ahead(&zone, utc)?;
            // Once more at the guess, for a reset across a change of the clocks.
            Some(utc - ahead(&zone, utc - first).unwrap_or(first))
        }
    }
}

/// Today's date on the zone's wall clock.
fn today(zone: &Zone, now: &Now) -> Option<Day> {
    let there = match zone {
        Zone::Hours(hours) => Some(hours * 3_600_000),
        Zone::Here => None,
        Zone::Named(name) => TimeZone::get(name)
            .ok()
            .and_then(|zone| ahead(&zone, now.at)),
    };
    let there = there.or_else(|| ahead(&now.here, now.at))?;
    let date = TimeZone::UTC.to_datetime(Timestamp::from_millisecond(now.at + there).ok()?);
    Some(Day {
        year: i64::from(date.year()),
        month: i64::from(date.month()) - 1,
        day: i64::from(date.day()),
    })
}

/// A run of digits a pattern found.
fn count(digits: Option<&str>) -> i64 {
    digits.and_then(|text| text.parse().ok()).unwrap_or(0)
}

/// A reset said as a time on a clock: "try again at 3:05 PM" (Codex, this computer's time), "resets 3pm
/// (Europe/Budapest)" and "resets Oct 24, 3pm (Europe/Budapest)" (Claude Code), "resets at 3:05 PM PDT" (Gemini's),
/// "reset on October 23, 2026 at 3:05 PM" (Copilot), "refresh on July 15, 2026" (Antigravity), "reset at 07-27 09:25:00
/// UTC" (Qwen Code). A time with no day is the next one to come.
fn clock_time(text: &str, now: &Now) -> Option<i64> {
    if let Some([_, month, day, hour, minute, second]) = MONTH_DAY.exec(text) {
        let this = today(&Zone::Hours(0), now)?.year;
        let time = Time {
            hour: count(hour),
            minute: count(minute),
            second: count(second),
        };
        let within = |year: i64| {
            // A month past the twelfth is the next year's.
            let month = count(month) - 1;
            let day = Day {
                year: year + month.div_euclid(12),
                month: month.rem_euclid(12),
                day: count(day),
            };
            utc(day, time)
        };
        let at = within(this);
        return Some(if at < now.at { within(this + 1) } else { at });
    }
    let [_, month, day, year, hour, minute, half, named, letters] = CLOCK.exec(text)?;
    let month = match month {
        None => None,
        Some(name) => {
            let short = name.get(..3).unwrap_or(name).to_ascii_lowercase();
            Some(MONTHS.iter().position(|one| *one == short)?)
        }
    };
    if month.is_none() && hour.is_none() {
        return None;
    }
    let zone = match (named, letters.and_then(hours_of)) {
        (Some(name), _) => Zone::Named(name),
        (None, Some(hours)) => Zone::Hours(hours),
        (None, None) => Zone::Here,
    };
    let evening = half.is_some_and(|half| half.eq_ignore_ascii_case("p"));
    let time = Time {
        hour: hour.map_or(0, |hour| {
            count(Some(hour)) % 12 + if evening { 12 } else { 0 }
        }),
        minute: count(minute),
        second: 0,
    };
    let today = today(&zone, now)?;
    let date = match month {
        None => today,
        Some(month) => Day {
            year: year.map_or(today.year, |year| count(Some(year))),
            month: i64::try_from(month).ok()?,
            day: count(day),
        },
    };
    let at = instant(date, time, &zone, &now.here)?;
    if at > now.at {
        return Some(at);
    }
    // Past already: the same time tomorrow, or the same day next year where no year was said.
    let next = match (month, year) {
        (None, _) => Day {
            day: date.day + 1,
            ..date
        },
        (Some(_), None) => Day {
            year: date.year + 1,
            ..date
        },
        (Some(_), Some(_)) => return Some(at),
    };
    instant(next, time, &zone, &now.here)
}

/// When a limit resets, as ISO 8601 in UTC: `…|1759075200`, in epoch seconds; an ISO 8601 time; a length from now ("try
/// again in 2 hours 13 minutes", "in under a minute", "reset after 19h14m47s", "Suggested retry after 68940s"); or a time
/// on a clock. None where the text names none, or one no calendar has.
pub fn reset_time(text: &str, now: &Now) -> Option<String> {
    if let Some([_, Some(seconds)]) = EPOCH.exec(text) {
        return dates::iso(count(Some(seconds)) * 1000);
    }
    if let Some([_, Some(iso)]) = ISO.exec(text) {
        return dates::iso(date_parse(&with_colon(iso))?);
    }
    if SOON.test(text) {
        return dates::iso(now.at + 60_000);
    }
    if let Some([_, Some(relative)]) = RELATIVE.exec(text)
        && let Some(length) = length_of(relative)
    {
        // Past what a time can be, it saturates, and is none.
        return dates::iso(now.at.saturating_add(length as i64));
    }
    dates::iso(clock_time(text, now)?)
}

/// An ISO time with its offset's hours and minutes apart (`+0200` is `+02:00`).
fn with_colon(iso: &str) -> String {
    match iso
        .len()
        .checked_sub(5)
        .and_then(|at| iso.split_at_checked(at))
    {
        Some((time, offset)) if offset.starts_with(['+', '-']) => {
            let (hours, minutes) = offset.split_at(3);
            format!("{time}{hours}:{minutes}")
        }
        _ => iso.to_owned(),
    }
}
