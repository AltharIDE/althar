//! Times as passes and trust bundles write them, and the clock they're read against.
//!
//! Althar Cloud writes every time with JavaScript's `toISOString`: `2026-11-30T14:20:00.000Z`, in UTC, to the
//! millisecond. That is the only form accepted, so a time means the same instant to every reader. The clock is a
//! trait so tests can stand anywhere in a pass's life; the relay's timers still run on tokio's monotonic time.

use std::{
    fmt,
    sync::atomic::{AtomicI64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

/// Milliseconds since the Unix epoch, in UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

const MS_PER_DAY: i64 = 86_400_000;

impl Timestamp {
    /// The instant `millis` milliseconds after the Unix epoch.
    pub const fn from_millis(millis: i64) -> Self {
        Self(millis)
    }

    /// Milliseconds since the Unix epoch.
    pub const fn millis(self) -> i64 {
        self.0
    }

    /// This instant moved by `millis`, saturating at the ends of time.
    pub const fn add_millis(self, millis: i64) -> Self {
        Self(self.0.saturating_add(millis))
    }

    /// Reads `YYYY-MM-DDTHH:MM:SS.sssZ`, as `toISOString` writes it, or `YYYY-MM-DDTHH:MM:SSZ` (PROTOCOL.md §3.1): a
    /// real date, in UTC, no leap second.
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        let separators: &[(usize, u8)] = match bytes.len() {
            24 => &[
                (4, b'-'),
                (7, b'-'),
                (10, b'T'),
                (13, b':'),
                (16, b':'),
                (19, b'.'),
                (23, b'Z'),
            ],
            20 => &[
                (4, b'-'),
                (7, b'-'),
                (10, b'T'),
                (13, b':'),
                (16, b':'),
                (19, b'Z'),
            ],
            _ => return None,
        };
        for &(index, expected) in separators {
            if bytes[index] != expected {
                return None;
            }
        }
        let number = |from: usize, to: usize| -> Option<i64> {
            bytes[from..to].iter().try_fold(0i64, |value, byte| {
                byte.is_ascii_digit()
                    .then(|| value * 10 + i64::from(byte - b'0'))
            })
        };
        let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
        let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
        let millis = if bytes.len() == 24 {
            number(20, 23)?
        } else {
            0
        };
        if !(1..=12).contains(&month)
            || day < 1
            || day > days_in_month(year, month)
            || hour > 23
            || minute > 59
            || second > 59
        {
            return None;
        }
        let days = days_from_civil(year, month, day);
        Some(Self(
            days * MS_PER_DAY + ((hour * 60 + minute) * 60 + second) * 1000 + millis,
        ))
    }
}

impl fmt::Display for Timestamp {
    /// Writes the instant as `toISOString` does, for the years it writes with four digits.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let days = self.0.div_euclid(MS_PER_DAY);
        let rest = self.0.rem_euclid(MS_PER_DAY);
        let (year, month, day) = civil_from_days(days);
        let (hour, minute) = (rest / 3_600_000, rest / 60_000 % 60);
        let (second, millis) = (rest / 1000 % 60, rest % 1000);
        write!(
            f,
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z"
        )
    }
}

fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The date of a day counted from 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Where the relay reads the time of day: passes' and bundles' windows, epochs, the `displaced` notice.
pub trait Clock: Send + Sync + 'static {
    /// The current time.
    fn now(&self) -> Timestamp;
}

/// The system's clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let millis = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(since) => i64::try_from(since.as_millis()).unwrap_or(i64::MAX),
            // A clock set before 1970 reads as 1970: every pass and bundle is then not yet valid.
            Err(_) => 0,
        };
        Timestamp(millis)
    }
}

/// The system's clock moved by an offset that can change while it runs: tests stand at a pass's start, or past its
/// end, while real time and tokio's timers keep flowing.
#[derive(Debug, Default)]
pub struct OffsetClock {
    offset: AtomicI64,
}

impl OffsetClock {
    /// A clock that reads `at` now.
    pub fn at(at: Timestamp) -> Self {
        let clock = Self::default();
        clock.set(at);
        clock
    }

    /// Reads `at` from now on, moving on from there.
    pub fn set(&self, at: Timestamp) {
        let offset = at.millis().saturating_sub(SystemClock.now().millis());
        self.offset.store(offset, Ordering::Relaxed);
    }

    /// Moves the clock on by `millis`.
    pub fn advance(&self, millis: i64) {
        self.offset.fetch_add(millis, Ordering::Relaxed);
    }
}

impl Clock for OffsetClock {
    fn now(&self) -> Timestamp {
        SystemClock
            .now()
            .add_millis(self.offset.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_the_form_to_iso_string_writes() {
        let at = Timestamp::parse("2026-11-30T14:20:00.000Z");
        assert_eq!(at, Some(Timestamp::from_millis(1_796_048_400_000)));
        assert_eq!(
            Timestamp::from_millis(1_796_048_400_000).to_string(),
            "2026-11-30T14:20:00.000Z"
        );
        for text in [
            "1970-01-01T00:00:00.000Z",
            "2000-02-29T23:59:59.999Z",
            "2024-12-31T12:00:00.001Z",
            "1969-12-31T23:59:59.999Z",
            "0001-01-01T00:00:00.000Z",
            "9999-12-31T23:59:59.999Z",
        ] {
            let parsed = Timestamp::parse(text).map(|at| at.to_string());
            assert_eq!(parsed.as_deref(), Some(text));
        }
        assert_eq!(
            Timestamp::parse("1969-12-31T23:59:59.999Z"),
            Some(Timestamp::from_millis(-1))
        );
        // Whole seconds may leave the milliseconds out (§3.1); they mean the same instant.
        assert_eq!(
            Timestamp::parse("2026-11-30T14:20:00Z"),
            Timestamp::parse("2026-11-30T14:20:00.000Z")
        );
        assert_eq!(
            Timestamp::parse("2000-02-29T23:59:59Z")
                .map(|at| at.to_string())
                .as_deref(),
            Some("2000-02-29T23:59:59.000Z")
        );
    }

    #[test]
    fn refuses_every_other_form_and_impossible_dates() {
        for text in [
            "",
            "2026-11-30T14:20:00.0Z",
            "2026-11-30T14:20:00.00Z",
            "2026-11-30T14:20Z",
            "2026-11-30T14:20:00+00:00",
            "2026-11-30T14:20:0000Z",
            "2026-11-30T14:20:00.000+00:00",
            "2026-11-30 14:20:00.000Z",
            "2026-11-30T14:20:00.0000Z",
            "2026-11-30t14:20:00.000z",
            "+02026-11-30T14:20:00.000Z",
            "2026-13-01T00:00:00.000Z",
            "2026-00-01T00:00:00.000Z",
            "2026-02-29T00:00:00.000Z",
            "1900-02-29T00:00:00.000Z",
            "2026-04-31T00:00:00.000Z",
            "2026-11-30T24:00:00.000Z",
            "2026-11-30T23:60:00.000Z",
            "2026-11-30T23:59:60.000Z",
            "2026-11-3OT14:20:00.000Z",
            "2026-11-30T14:20:00.-00Z",
            "２026-11-30T14:20:00.000Z",
        ] {
            assert_eq!(Timestamp::parse(text), None, "{text}");
        }
    }

    #[test]
    fn an_offset_clock_stands_where_it_is_put_and_moves_on() {
        let start = Timestamp::parse("2026-12-01T09:00:00.000Z").unwrap_or(Timestamp(0));
        let clock = OffsetClock::at(start);
        let now = clock.now().millis() - start.millis();
        assert!((0..1000).contains(&now), "{now}");
        clock.advance(3_600_000);
        let later = clock.now().millis() - start.millis();
        assert!((3_600_000..3_601_000).contains(&later), "{later}");
    }
}
