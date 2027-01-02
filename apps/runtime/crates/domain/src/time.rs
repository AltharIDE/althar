//! An instant as Althar records it: UTC, ISO 8601 with milliseconds, `2026-09-28T20:34:23.123Z`, as JavaScript's
//! `toISOString` writes it (`@althar/domain`'s `Timestamp`, `now`). Stored as text, it sorts in time order.

use std::error::Error;
use std::fmt::{self, Debug, Display};
use std::str::FromStr;

/// `@althar/domain`'s pattern for a `Timestamp`, which `Timestamp::parse` checks by hand; the generator refuses to run
/// where the TypeScript's says anything else (packages/domain/scripts/rust.ts).
pub const TIMESTAMP_PATTERN: &str = r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$";

/// The first instant JavaScript writes with a year of four digits, `0000-01-01T00:00:00.000Z`.
const EARLIEST: i64 = -62_167_219_200_000;

/// The last, `9999-12-31T23:59:59.999Z`.
const LATEST: i64 = 253_402_300_799_999;

/// An instant in UTC as ISO 8601 with milliseconds: 24 characters, kept as they are written.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Timestamp([u8; 24]);

impl Timestamp {
    /// The timestamp `text` is, where it matches `@althar/domain`'s pattern, `^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$`.
    /// The pattern is all the TypeScript checks, so a date that doesn't exist, as `2026-02-30`, is one too.
    pub fn parse(text: &str) -> Result<Self, InvalidTimestamp> {
        let invalid = || InvalidTimestamp {
            text: text.to_owned(),
        };
        let bytes: [u8; 24] = text.as_bytes().try_into().map_err(|_| invalid())?;
        let written = bytes.iter().enumerate().all(|(at, &byte)| match at {
            4 | 7 => byte == b'-',
            10 => byte == b'T',
            13 | 16 => byte == b':',
            19 => byte == b'.',
            23 => byte == b'Z',
            _ => byte.is_ascii_digit(),
        });
        if written {
            Ok(Self(bytes))
        } else {
            Err(invalid())
        }
    }

    /// The instant `millis` milliseconds from the epoch, written as JavaScript's `toISOString` writes it, as
    /// `@althar/domain`'s `now` makes one of the clock's time. JavaScript writes a year before 0 or after 9999 with a
    /// sign and six digits, which isn't a timestamp, so `now` fails there and so does this.
    pub fn from_millis(millis: i64) -> Result<Self, TimestampOutOfRange> {
        if !(EARLIEST..=LATEST).contains(&millis) {
            return Err(TimestampOutOfRange { millis });
        }
        let days = millis.div_euclid(86_400_000);
        let in_day = millis.rem_euclid(86_400_000);
        let (year, month, day) = civil_of_days(days);
        let mut written = [0u8; 24];
        let mut at = 0;
        let mut put = |value: i64, digits: u32, then: Option<u8>| {
            for place in (0..digits).rev() {
                let digit = (value / 10_i64.pow(place)) % 10;
                written[at] = b'0' + digit as u8;
                at += 1;
            }
            if let Some(then) = then {
                written[at] = then;
                at += 1;
            }
        };
        put(year, 4, Some(b'-'));
        put(month, 2, Some(b'-'));
        put(day, 2, Some(b'T'));
        put(in_day / 3_600_000, 2, Some(b':'));
        put(in_day / 60_000 % 60, 2, Some(b':'));
        put(in_day / 1000 % 60, 2, Some(b'.'));
        put(in_day % 1000, 3, Some(b'Z'));
        Ok(Self(written))
    }

    /// The timestamp as it is written.
    pub fn as_str(&self) -> &str {
        // Only ASCII is ever kept: `parse` and `from_millis` check and write nothing else.
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

/// The date of a day counted from the epoch (Howard Hinnant's `civil_from_days`).
fn civil_of_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

impl Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.as_str())
    }
}

impl Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Timestamp({})", self.as_str())
    }
}

impl FromStr for Timestamp {
    type Err = InvalidTimestamp;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl TryFrom<&str> for Timestamp {
    type Error = InvalidTimestamp;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        Self::parse(text)
    }
}

impl serde::Serialize for Timestamp {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for Timestamp {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl serde::de::Visitor<'_> for Visitor {
            type Value = Timestamp;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an instant in UTC with milliseconds, as 2026-09-28T20:34:23.123Z")
            }

            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Timestamp, E> {
                Timestamp::parse(text).map_err(E::custom)
            }
        }

        deserializer.deserialize_str(Visitor)
    }
}

/// Text that isn't a timestamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidTimestamp {
    /// What was read.
    pub text: String,
}

impl Display for InvalidTimestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` isn't an instant in UTC with milliseconds, as 2026-09-28T20:34:23.123Z",
            self.text
        )
    }
}

impl Error for InvalidTimestamp {}

/// A time with no timestamp: before the year 0, or after 9999.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimestampOutOfRange {
    /// The time, in milliseconds since the epoch.
    pub millis: i64,
}

impl Display for TimestampOutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} ms from the epoch is outside the years 0 to 9999, which a timestamp holds",
            self.millis
        )
    }
}

impl Error for TimestampOutOfRange {}
