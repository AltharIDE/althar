//! How long until a reset, and a clock for a time past; and, beside them, the other times the thread says.
//!
//! The clock cases are said in UTC with the words' own English (24-hour clock, "12 Oct"), where the TS reads them from
//! the system's locale.

use althar_window::shared::words::{
    ago_in, clock_in, running, running_calmly, time_left, took, took_between,
};
use jiff::{Timestamp, tz::TimeZone};

const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;

fn now() -> Timestamp {
    "2026-10-15T10:00:00.000Z".parse().unwrap()
}

fn after(ms: i64) -> String {
    Timestamp::from_millisecond(now().as_millisecond() + ms)
        .unwrap()
        .to_string()
}

fn left(ms: i64) -> Option<String> {
    time_left(&after(ms), now())
}

#[test]
fn counts_minutes_under_an_hour_rounded_up_so_it_never_says_0_before_the_reset() {
    assert_eq!(left(1_000).as_deref(), Some("in 1m"));
    assert_eq!(left(45 * MIN).as_deref(), Some("in 45m"));
    assert_eq!(left(59 * MIN + 1_000).as_deref(), Some("in 1h"));
}

#[test]
fn counts_hours_and_minutes_under_a_day() {
    assert_eq!(left(HOUR).as_deref(), Some("in 1h"));
    assert_eq!(left(2 * HOUR + 10 * MIN).as_deref(), Some("in 2h 10m"));
    assert_eq!(left(23 * HOUR + 59 * MIN).as_deref(), Some("in 23h 59m"));
}

#[test]
fn counts_days_and_hours_from_a_day() {
    assert_eq!(left(DAY).as_deref(), Some("in 1d"));
    assert_eq!(left(DAY + 30 * MIN).as_deref(), Some("in 1d"));
    assert_eq!(left(27 * HOUR).as_deref(), Some("in 1d 3h"));
    assert_eq!(left(4 * DAY + 2 * HOUR).as_deref(), Some("in 4d 2h"));
}

#[test]
fn says_nothing_for_a_time_now_or_past_or_one_that_is_not_a_time() {
    assert_eq!(time_left(&now().to_string(), now()), None);
    assert_eq!(left(-5 * MIN), None);
    assert_eq!(time_left("", now()), None);
}

#[test]
fn gives_the_date_of_a_past_time_which_a_weekday_would_read_as_the_coming_one() {
    let utc = TimeZone::UTC;
    // Five days back: its date and time (Sat 10 Oct, 10:00).
    assert_eq!(clock_in(&after(-5 * DAY), now(), &utc), "10 Oct 10:00");
    // Three days ahead: the weekday names it (Sun 18 Oct).
    assert_eq!(clock_in(&after(3 * DAY), now(), &utc), "Sun 10:00");
    // Today: the time alone.
    assert_eq!(clock_in(&after(2 * HOUR), now(), &utc), "12:00");
    assert_eq!(clock_in("", now(), &utc), "");
}

#[test]
fn says_how_long_ago_by_the_minute_the_hour_then_the_date() {
    let utc = TimeZone::UTC;
    let ago = |ms: i64| ago_in(&after(-ms), now(), &utc);
    assert_eq!(ago(10_000), "just now");
    assert_eq!(ago(4 * MIN), "4m ago");
    assert_eq!(ago(2 * HOUR), "2h ago");
    assert_eq!(ago(3 * DAY), "12 Oct");
    assert_eq!(ago_in("nonsense", now(), &utc), "");
}

#[test]
fn says_how_long_something_took_and_has_run() {
    assert_eq!(took("2026-10-15T10:00:00Z", "2026-10-15T10:00:12Z"), "12s");
    assert_eq!(
        took("2026-10-15T10:00:00Z", "2026-10-15T10:03:05Z"),
        "3m 5s"
    );
    assert_eq!(took_between(Some(0), Some(64 * MIN)), "1h 4m");
    assert_eq!(took_between(None, Some(0)), "");
    assert_eq!(
        running("2026-10-15T10:00:00Z", "2026-10-15T10:00:40Z"),
        "40s"
    );
    assert_eq!(
        running("2026-10-15T10:00:00Z", "2026-10-15T10:06:30Z"),
        "6m"
    );
    assert_eq!(
        running("2026-10-15T10:00:00Z", "2026-10-15T11:04:00Z"),
        "1h 4m"
    );
    assert_eq!(
        running("2026-10-15T10:00:00Z", "2026-10-21T13:00:00Z"),
        "6d 3h"
    );
    assert_eq!(
        running_calmly("2026-10-15T10:00:00Z", "2026-10-15T10:00:40Z"),
        "just now"
    );
    assert_eq!(
        running_calmly("2026-10-15T10:00:00Z", "2026-10-15T10:06:30Z"),
        "6m"
    );
    assert_eq!(running("", "2026-10-15T10:00:00Z"), "");
}
