//! Times as the thread says them (`shared/words/time.ts`): "just now", "4m ago", "2h ago", then the date. The kit's
//! components take them already written. A time that isn't one, such as an empty one, says nothing: never "Invalid
//! Date" or "NaN".
//!
//! Dates are said as English (`en-GB`, the words' own tag) says them: "12 Oct", a 24-hour clock, "Fri". Each that says a
//! day or a clock has a form that takes the time zone (`ago_in`, `clock_in`), and a plain one in the system's.
//!
//! Not ported: `useNow` and its shared per-pace timers (`SECOND`, `MINUTE` are the paces): a view's scope owns the
//! timer that reads the clock again.

use althar_words::words;
use jiff::{Timestamp, tz::TimeZone};

/// The paces the time is read at, in milliseconds: each second, for how long something has worked; each minute, for how
/// long ago it was.
pub const SECOND: i64 = 1000;
pub const MINUTE: i64 = 60_000;

/// An instant, where it is one a date can be read from.
fn read(iso: &str) -> Option<Timestamp> {
    iso.parse::<Timestamp>().ok()
}

/// A day and its month (12 Oct).
fn day_and_month(at: Timestamp, zone: &TimeZone) -> String {
    at.to_zoned_datetime(zone.clone())
        .strftime("%-d %b")
        .to_string()
}

/// How long ago, in the system's time zone.
pub fn ago(iso: &str, now: Timestamp) -> String {
    ago_in(iso, now, &TimeZone::system())
}

/// How long ago: "just now", "4m ago", "2h ago", then the date in `zone`.
pub fn ago_in(iso: &str, now: Timestamp, zone: &TimeZone) -> String {
    let Some(at) = read(iso) else {
        return String::new();
    };
    let seconds = ((now.as_millisecond() - at.as_millisecond()) as f64 / 1000.0)
        .round()
        .max(0.0);
    let text = words().app.shared.time;
    if seconds < 45.0 {
        return text.just_now.to_string();
    }
    let minutes = (seconds / 60.0).round();
    if minutes < 60.0 {
        return text.minutes_ago(minutes);
    }
    let hours = (minutes / 60.0).round();
    if hours < 24.0 {
        return text.hours_ago(hours);
    }
    day_and_month(at, zone)
}

/// When something comes back, as a clock says it, in the system's time zone.
pub fn clock(iso: &str, now: Timestamp) -> String {
    clock_in(iso, now, &TimeZone::system())
}

/// When something comes back, as a clock says it: the time, and the day where it isn't today.
pub fn clock_in(iso: &str, now: Timestamp, zone: &TimeZone) -> String {
    let Some(at) = read(iso) else {
        return String::new();
    };
    let here = at.to_zoned_datetime(zone.clone());
    let time = here.strftime("%H:%M").to_string();
    if here.date() == now.to_zoned_datetime(zone.clone()).date() {
        return time;
    }
    // A weekday names a coming day; a past one would read as the next such day, so it gets its date.
    let ahead = at.as_millisecond() - now.as_millisecond();
    let soon = (0..6 * 24 * 60 * 60 * 1000).contains(&ahead);
    let day = if soon {
        here.strftime("%a").to_string()
    } else {
        day_and_month(at, zone)
    };
    words().app.shared.time.day_at(&day, &time)
}

/// How long until a time, as a plan window's reset says it: "in 45m", "in 2h 10m", "in 1d 3h". Whole minutes, rounded up
/// so it never says 0 before it arrives; from a day, days and hours. None for a time that isn't one or has passed.
pub fn time_left(iso: &str, now: Timestamp) -> Option<String> {
    let at = read(iso)?;
    let ms = at.as_millisecond() - now.as_millisecond();
    if ms <= 0 {
        return None;
    }
    let text = words().app.shared.time;
    let minutes = (ms + MINUTE - 1) / MINUTE;
    if minutes < 60 {
        return Some(text.in_minutes(minutes as f64));
    }
    let hours = minutes / 60;
    let rest = minutes % 60;
    if hours < 24 {
        return Some(text.in_hours(hours as f64, rest as f64));
    }
    Some(text.in_days((hours / 24) as f64, (hours % 24) as f64))
}

/// How long something took, from two instants: "12s", "3m 5s", "1h 4m".
pub fn took(from: &str, to: &str) -> String {
    match (read(from), read(to)) {
        (Some(from), Some(to)) => {
            took_between(Some(from.as_millisecond()), Some(to.as_millisecond()))
        }
        _ => String::new(),
    }
}

/// As [`took`], from two instants already read, in milliseconds: nothing where either isn't one.
pub fn took_between(from: Option<i64>, to: Option<i64>) -> String {
    let (Some(from), Some(to)) = (from, to) else {
        return String::new();
    };
    let seconds = (((to - from) as f64) / 1000.0).round().max(0.0) as i64;
    let text = words().app.shared.time;
    if seconds < 60 {
        return text.seconds(seconds as f64);
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return text.minutes_seconds(minutes as f64, (seconds % 60) as f64);
    }
    text.hours_minutes((minutes / 60) as f64, (minutes % 60) as f64)
}

/// How long something has run, as a board's card says it: "40s", "6m", "1h 4m", "6d 3h".
pub fn running(from: &str, now: &str) -> String {
    let (Some(start), Some(end)) = (read(from), read(now)) else {
        return String::new();
    };
    let minutes = (end.as_millisecond() - start.as_millisecond()).max(0) / MINUTE;
    let text = words().app.shared.time;
    if minutes < 1 {
        return took(from, now);
    }
    if minutes < 60 {
        return text.minutes(minutes as f64);
    }
    let hours = minutes / 60;
    if hours < 24 {
        return text.hours_minutes(hours as f64, (minutes % 60) as f64);
    }
    text.days_hours((hours / 24) as f64, (hours % 24) as f64)
}

/// How long something has run, for a place meant to be glanced at, as the board: "just now" for its first minute, then as
/// [`running`] says it, so the words change once a minute rather than with every second.
pub fn running_calmly(from: &str, now: &str) -> String {
    let (Some(start), Some(end)) = (read(from), read(now)) else {
        return String::new();
    };
    if end.as_millisecond() - start.as_millisecond() < MINUTE {
        words().app.shared.time.just_now.to_string()
    } else {
        running(from, now)
    }
}
