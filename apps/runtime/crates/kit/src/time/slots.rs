//! An automation's slots (packages/runtime/src/kit/time/slots.ts; docs/plans/automations.md, "Schedules"). A slot is the
//! local date and time its schedule says, `2026-10-21T09:00`, not when it starts: it is how an occurrence is told apart
//! from every other, so a day's 9:00 runs once however the clock moves. Its time comes in the computer's zone of the
//! moment, as Calendar's floating times do: a 2:30 a daylight-saving change skips comes at 3:30, a 1:30 it repeats comes
//! the first time, and flying across zones never brings a day's 9:00 twice.
//!
//! Instants are milliseconds since the epoch, as the clock reads them (`crate::clock`), and the answers are the
//! TypeScript's, held to it by vectors (tests/slots.rs): where the two would part, the TypeScript's is kept.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use jiff::SignedDuration;
use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

/// Never more than this after its time: a nightly 2:00 still runs at 8:52, and nothing older does.
pub const MOST_LATE: Duration = Duration::from_secs(12 * 60 * 60);

/// How far after its time an automation starts at most, so those due together start apart.
pub const MOST_STAGGER: Duration = Duration::from_secs(4 * 60);

const MINUTE: i64 = 60_000;

/// A local date and time, to the minute, written `2026-10-21T09:00`. Slots order as their text does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Slot(DateTime);

impl Slot {
    /// The slot at a date and time, where they are one: none for 30 February or 24:00.
    pub fn new(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Option<Self> {
        DateTime::new(year, month, day, hour, minute, 0, 0)
            .ok()
            .map(Self)
    }

    /// Its date and time.
    pub fn datetime(self) -> DateTime {
        self.0
    }

    /// Its date.
    pub fn date(self) -> Date {
        self.0.date()
    }

    /// The slot a date and time fall in: the minute they are in.
    fn of(datetime: DateTime) -> Self {
        Self(datetime).at(datetime.hour(), datetime.minute())
    }

    /// Moved on by days and minutes, on the calendar alone.
    fn moved(self, days: i64, minutes: i64) -> Self {
        Self(
            self.0
                .saturating_add(SignedDuration::from_mins(days * 24 * 60 + minutes)),
        )
    }

    /// The same day at another time, to the minute.
    fn at(self, hour: i8, minute: i8) -> Self {
        Self(
            self.0
                .date()
                .to_datetime(Time::midnight())
                .saturating_add(SignedDuration::from_mins(
                    i64::from(hour) * 60 + i64::from(minute),
                )),
        )
    }

    /// Its day of the week.
    fn weekday(self) -> Weekday {
        self.0.weekday()
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = self.0;
        write!(
            f,
            "{:04}-{:02}-{:02}T{:02}:{:02}",
            at.year(),
            at.month(),
            at.day(),
            at.hour(),
            at.minute()
        )
    }
}

/// Why text isn't a slot: it is written `2026-10-21T09:00`, a date and time that are one.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} isn't a slot: one is written 2026-10-21T09:00")]
pub struct NotASlot(String);

impl FromStr for Slot {
    type Err = NotASlot;

    fn from_str(text: &str) -> Result<Self, NotASlot> {
        let refused = || NotASlot(text.to_owned());
        let bytes = text.as_bytes();
        // ASCII, so each part below is sliced between characters.
        let shape = text.is_ascii()
            && bytes.len() == 16
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes[10] == b'T'
            && bytes[13] == b':';
        if !shape {
            return Err(refused());
        }
        let number = |from: usize, to: usize| -> Result<i16, NotASlot> {
            let digits = &text[from..to];
            if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(refused());
            }
            digits.parse().map_err(|_| refused())
        };
        let small = |from: usize, to: usize| -> Result<i8, NotASlot> {
            i8::try_from(number(from, to)?).map_err(|_| refused())
        };
        Self::new(
            number(0, 4)?,
            small(5, 7)?,
            small(8, 10)?,
            small(11, 13)?,
            small(14, 16)?,
        )
        .ok_or_else(refused)
    }
}

impl Serialize for Slot {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Slot {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// A time of day on a 24-hour clock, to the minute: `09:00`, `22:30`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TimeOfDay {
    hour: i8,
    minute: i8,
}

impl TimeOfDay {
    /// The time at an hour (0 to 23) and a minute (0 to 59), where they are one.
    pub fn new(hour: i8, minute: i8) -> Option<Self> {
        ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some(Self { hour, minute })
    }

    /// Its hour, 0 to 23.
    pub fn hour(self) -> i8 {
        self.hour
    }

    /// Its minute, 0 to 59.
    pub fn minute(self) -> i8 {
        self.minute
    }
}

impl fmt::Display for TimeOfDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

impl FromStr for TimeOfDay {
    type Err = String;

    /// As the contract reads one: two digits for the hour, two for the minute (`^([01]\d|2[0-3]):[0-5]\d$`).
    fn from_str(text: &str) -> Result<Self, String> {
        let refused = || format!("{text:?} isn't a time of day: one is written 09:00");
        let bytes = text.as_bytes();
        if !text.is_ascii()
            || bytes.len() != 5
            || bytes[2] != b':'
            || !text[..2]
                .bytes()
                .chain(text[3..].bytes())
                .all(|b| b.is_ascii_digit())
        {
            return Err(refused());
        }
        let hour = text[..2].parse().map_err(|_| refused())?;
        let minute = text[3..].parse().map_err(|_| refused())?;
        Self::new(hour, minute).ok_or_else(refused)
    }
}

/// A minute past the hour, 0 to 59.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Minute(i8);

impl Minute {
    /// The minute, where it is one of an hour.
    pub fn new(minute: i8) -> Option<Self> {
        (0..60).contains(&minute).then_some(Self(minute))
    }

    /// The minute, 0 to 59.
    pub fn get(self) -> i8 {
        self.0
    }
}

/// When an automation runs at a time (the contract's `TimedSchedule`): on some days of the week at a time, or every
/// hour at a minute. It reads and writes the contract's JSON: `{"every":"week","days":[1,2],"at":"09:00"}`, with each
/// day as ISO numbers it (1 is Monday, 7 Sunday), or `{"every":"hour","minute":15}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Wire", into = "Wire")]
pub enum TimedSchedule {
    /// On the days named, at the time, where the computer is.
    Week {
        /// The days, one at least.
        days: Vec<Weekday>,
        /// The time on each.
        at: TimeOfDay,
    },
    /// Every hour, at the minute past.
    Hour {
        /// The minute past each hour.
        minute: Minute,
    },
}

/// A timed schedule as the contract's JSON has it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "every", rename_all = "lowercase")]
enum Wire {
    Week { days: Vec<i8>, at: String },
    Hour { minute: i64 },
}

impl TryFrom<Wire> for TimedSchedule {
    type Error = String;

    /// As the contract checks one: at least one day, each 1 to 7; a time of day; a minute of an hour.
    fn try_from(wire: Wire) -> Result<Self, String> {
        match wire {
            Wire::Week { days, at } => {
                if days.is_empty() {
                    return Err("a weekly schedule names a day at least".to_owned());
                }
                let days = days
                    .into_iter()
                    .map(|day| {
                        Weekday::from_monday_one_offset(day).map_err(|_| {
                            format!("{day} isn't a day of the week: they are 1 (Monday) to 7")
                        })
                    })
                    .collect::<Result<_, _>>()?;
                Ok(Self::Week {
                    days,
                    at: at.parse()?,
                })
            }
            Wire::Hour { minute } => i8::try_from(minute)
                .ok()
                .and_then(Minute::new)
                .map(|minute| Self::Hour { minute })
                .ok_or_else(|| format!("{minute} isn't a minute past the hour")),
        }
    }
}

impl From<TimedSchedule> for Wire {
    fn from(schedule: TimedSchedule) -> Self {
        match schedule {
            TimedSchedule::Week { days, at } => Self::Week {
                days: days.iter().map(|day| day.to_monday_one_offset()).collect(),
                at: at.to_string(),
            },
            TimedSchedule::Hour { minute } => Self::Hour {
                minute: i64::from(minute.get()),
            },
        }
    }
}

/// The schedule's first slot after a local time.
pub fn slot_after(schedule: &TimedSchedule, local: Slot) -> Slot {
    match schedule {
        TimedSchedule::Hour { minute } => {
            let here = local.at(local.0.hour(), minute.get());
            if here > local {
                here
            } else {
                here.moved(0, 60)
            }
        }
        TimedSchedule::Week { days, at } => {
            for day in 0..=7 {
                let candidate = local.moved(day, 0).at(at.hour, at.minute);
                if candidate > local && days.contains(&candidate.weekday()) {
                    return candidate;
                }
            }
            // Unreachable with at least one day: a week on always has it.
            local.moved(7, 0).at(at.hour, at.minute)
        }
    }
}

/// The schedule's last slot at or before a local time.
pub fn slot_at_or_before(schedule: &TimedSchedule, local: Slot) -> Slot {
    match schedule {
        TimedSchedule::Hour { minute } => {
            let here = local.at(local.0.hour(), minute.get());
            if here <= local {
                here
            } else {
                here.moved(0, -60)
            }
        }
        TimedSchedule::Week { days, at } => {
            for day in 0..=7 {
                let candidate = local.moved(-day, 0).at(at.hour, at.minute);
                if candidate <= local && days.contains(&candidate.weekday()) {
                    return candidate;
                }
            }
            local.moved(-7, 0).at(at.hour, at.minute)
        }
    }
}

/// A zone a slot's time comes in, by its name as the TypeScript's `DateTime.makeZoned` reads one: an offset
/// (`+05:30`, `GMT-03:00`), else a time zone the database names, whatever its case (`Europe/London`). A name that is
/// neither reads as UTC, as the TypeScript falls back to UTC for a zone it can't make.
#[derive(Clone, Debug)]
pub struct Zone {
    name: String,
    rules: Rules,
}

/// Files a system's zoneinfo holds beside its zones, which jiff reads as zones by their names and JavaScript's Intl knows
/// none of: `posixrules` (New York's rules, on Linux) and `localtime` (the computer's own). As the TypeScript can't make
/// a zone of either, they read as UTC here too.
const NOT_ZONES: [&str; 2] = ["posixrules", "localtime"];

#[derive(Clone, Debug)]
enum Rules {
    /// A time zone of the database, with its changes.
    Named(TimeZone),
    /// A fixed offset from UTC, in milliseconds: that of an offset's name, or none for a name the database doesn't know.
    Offset(i64),
}

impl Zone {
    /// The zone a name names.
    pub fn named(name: &str) -> Self {
        // Effect reads a name that starts as an offset does as one, whatever follows.
        let offset =
            name.starts_with(['+', '-']) || name.starts_with("GMT+") || name.starts_with("GMT-");
        let rules = if offset {
            Rules::Offset(offset_of(name).unwrap_or(0))
        } else if NOT_ZONES.iter().any(|not| name.eq_ignore_ascii_case(not)) {
            Rules::Offset(0)
        } else {
            TimeZone::get(name).map_or(Rules::Offset(0), Rules::Named)
        };
        Self {
            name: name.to_owned(),
            rules,
        }
    }

    /// The zone the computer is in now, as its clock says: its rules even where the computer gives them no name (an
    /// `/etc/localtime` copied rather than linked), named by `local_zone`.
    pub fn local() -> Self {
        Self {
            name: local_zone(),
            rules: Rules::Named(TimeZone::system()),
        }
    }

    /// Its name, as it was given.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// An offset's name as Effect's `DateTime` reads one: a sign, two digits of hours, maybe a colon, two of minutes, at the
/// end of the name (`+05:30`, `GMT-0300`), in milliseconds. None for a name that ends otherwise.
fn offset_of(name: &str) -> Option<i64> {
    // JavaScript's /([+-])(\d{2}):?(\d{2})$/: the first sign from which the rest of the name is the offset.
    name.char_indices().find_map(|(at, sign)| {
        let rest = name.get(at + 1..)?;
        let sign = match sign {
            '+' => 1,
            '-' => -1,
            _ => return None,
        };
        let digits: Vec<i64> = rest
            .chars()
            .filter(|c| *c != ':')
            .map(|c| c.to_digit(10).map(i64::from))
            .collect::<Option<_>>()?;
        let shape = match rest.len() {
            4 => digits.len() == 4,
            5 => digits.len() == 4 && rest.as_bytes()[2] == b':',
            _ => false,
        };
        shape.then(|| {
            sign * ((digits[0] * 10 + digits[1]) * 60 + digits[2] * 10 + digits[3]) * MINUTE
        })
    })
}

/// The name of the zone the computer is in now, as its clock says; UTC where the computer gives its zone no name.
pub fn local_zone() -> String {
    zone_said(TimeZone::system().iana_name().unwrap_or("UTC")).to_owned()
}

/// A zone as JavaScript says it: UTC by any of its names is `UTC`.
fn zone_said(name: &str) -> &str {
    const UTC: [&str; 9] = [
        "GMT",
        "GMT+0",
        "GMT-0",
        "GMT0",
        "Greenwich",
        "UCT",
        "UTC",
        "Universal",
        "Zulu",
    ];
    match UTC.contains(&name.strip_prefix("Etc/").unwrap_or(name)) {
        true => "UTC",
        false => name,
    }
}

/// When a local date and time comes in UTC, as though the zone were UTC, in milliseconds since the epoch.
fn utc_millis(slot: Slot) -> i64 {
    let epoch = DateTime::constant(1970, 1, 1, 0, 0, 0, 0);
    i64::try_from(slot.0.duration_since(epoch).as_millis()).unwrap_or(i64::MAX)
}

/// The local date and time of an instant, at an offset from UTC.
fn local_at_offset(at: i64, offset: i64) -> Slot {
    let epoch = DateTime::constant(1970, 1, 1, 0, 0, 0, 0);
    // To the minute it is in: an instant before the epoch, with seconds, is in the minute before its whole ones.
    let minutes = at.saturating_add(offset).div_euclid(MINUTE);
    Slot(epoch.saturating_add(SignedDuration::from_mins(minutes)))
}

/// When a slot comes in a zone, in milliseconds since the epoch: a time the zone skips comes as much later, one it
/// repeats the first time.
pub fn instant_of(slot: Slot, zone: &Zone) -> i64 {
    match &zone.rules {
        Rules::Named(tz) => tz
            .to_ambiguous_timestamp(slot.0)
            .compatible()
            .map_or_else(|_| utc_millis(slot), |at| at.as_millisecond()),
        Rules::Offset(offset) => utc_millis(slot) - offset,
    }
}

/// An instant's local date and time in a zone.
pub fn local_of(at: i64, zone: &Zone) -> Slot {
    match &zone.rules {
        Rules::Named(tz) => match jiff::Timestamp::from_millisecond(at) {
            Ok(instant) => Slot::of(tz.to_datetime(instant)),
            Err(_) => local_at_offset(at, 0),
        },
        Rules::Offset(offset) => local_at_offset(at, *offset),
    }
}

/// A fixed few minutes after its time, in milliseconds, the same for an automation every time, from its id: nine
/// automations due at 9:00 don't start at once, and nothing hammers the hour.
pub fn stagger_of(id: &str) -> i64 {
    // FNV-1a over the id's UTF-16 code units, as JavaScript's charCodeAt reads them: small, and the same everywhere.
    let hash = id.encode_utf16().fold(0x811c_9dc5_u32, |hash, unit| {
        (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193)
    });
    let seconds = i64::try_from(MOST_STAGGER.as_secs()).unwrap_or(i64::MAX);
    i64::from(hash) % (seconds + 1) * 1000
}

/// When a slot's run comes: its time, and the stagger after it. Whatever says or asks when one runs reckons it so, so a page
/// never promises one the clock lets go.
pub fn comes_at(slot: Slot, zone: &Zone, stagger: i64) -> i64 {
    instant_of(slot, zone) + stagger
}

/// The last slot whose time, and the stagger after it, has come by now.
pub fn last_come(schedule: &TimedSchedule, now: i64, zone: &Zone, stagger: i64) -> Slot {
    let mut slot = slot_at_or_before(schedule, local_of(now - stagger, zone));
    // A slot a daylight-saving change moved later may not have come yet.
    while comes_at(slot, zone, stagger) > now {
        slot = slot_at_or_before(schedule, slot.moved(0, -1));
    }
    slot
}

/// The first slot whose time, and the stagger after it, is still to come.
pub fn next_to_come(schedule: &TimedSchedule, now: i64, zone: &Zone, stagger: i64) -> Slot {
    let mut slot = slot_after(schedule, local_of(now - stagger, zone));
    // A local time the zone repeats came the first time already.
    while comes_at(slot, zone, stagger) <= now {
        slot = slot_after(schedule, slot);
    }
    slot
}

/// How long after its time a slot may still start, in milliseconds: half the time to the next, at most 12 hours. A
/// weekday 9:00 runs until 14:00, even on a Friday; an hourly one only within half an hour.
pub fn window_of(schedule: &TimedSchedule, slot: Slot, zone: &Zone) -> i64 {
    let gap = instant_of(slot_after(schedule, slot), zone) - instant_of(slot, zone);
    let most = i64::try_from(MOST_LATE.as_millis()).unwrap_or(i64::MAX);
    (gap.max(0) / 2).min(most)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(text: &str) -> Slot {
        text.parse().expect("a slot")
    }

    fn week(days: &[i8], at: &str) -> TimedSchedule {
        serde_json::from_value(serde_json::json!({ "every": "week", "days": days, "at": at }))
            .expect("a schedule")
    }

    fn hourly(minute: i8) -> TimedSchedule {
        TimedSchedule::Hour {
            minute: Minute::new(minute).expect("a minute"),
        }
    }

    fn weekdays() -> TimedSchedule {
        week(&[1, 2, 3, 4, 5], "09:00")
    }

    fn nightly() -> TimedSchedule {
        week(&[1, 2, 3, 4, 5, 6, 7], "02:00")
    }

    fn london() -> Zone {
        Zone::named("Europe/London")
    }

    const HOUR: i64 = 3_600_000;

    /// An instant, from a UTC time.
    fn utc(text: &str) -> i64 {
        instant_of(slot(text), &Zone::named("UTC"))
    }

    fn after(schedule: &TimedSchedule, local: &str) -> String {
        slot_after(schedule, slot(local)).to_string()
    }

    fn at_or_before(schedule: &TimedSchedule, local: &str) -> String {
        slot_at_or_before(schedule, slot(local)).to_string()
    }

    #[test]
    fn utc_is_said_by_one_name() {
        for name in ["UTC", "Etc/UTC", "GMT", "Etc/GMT0", "Zulu"] {
            assert_eq!(zone_said(name), "UTC", "{name}");
        }
        for name in ["Europe/London", "Etc/GMT+1"] {
            assert_eq!(zone_said(name), name);
        }
    }

    #[test]
    fn finds_the_next_slot_on_the_days_it_names() {
        // 21 October 2026 is a Wednesday.
        assert_eq!(after(&weekdays(), "2026-10-21T08:59"), "2026-10-21T09:00");
        assert_eq!(after(&weekdays(), "2026-10-21T09:00"), "2026-10-22T09:00");
        // Friday after 9 goes to Monday.
        assert_eq!(after(&weekdays(), "2026-10-23T10:00"), "2026-10-26T09:00");
        // Across a month and a year.
        assert_eq!(after(&nightly(), "2025-12-31T03:00"), "2026-01-01T02:00");
    }

    #[test]
    fn finds_the_last_slot_at_or_before_a_time() {
        assert_eq!(
            at_or_before(&weekdays(), "2026-10-21T09:00"),
            "2026-10-21T09:00"
        );
        assert_eq!(
            at_or_before(&weekdays(), "2026-10-21T08:59"),
            "2026-10-20T09:00"
        );
        // Monday morning before 9 goes back to Friday.
        assert_eq!(
            at_or_before(&weekdays(), "2026-10-26T08:00"),
            "2026-10-23T09:00"
        );
    }

    #[test]
    fn runs_every_hour_at_its_minute() {
        let hourly = hourly(15);
        assert_eq!(after(&hourly, "2026-10-21T09:14"), "2026-10-21T09:15");
        assert_eq!(after(&hourly, "2026-10-21T09:15"), "2026-10-21T10:15");
        assert_eq!(after(&hourly, "2026-10-21T23:30"), "2026-10-22T00:15");
        assert_eq!(
            at_or_before(&hourly, "2026-10-21T09:14"),
            "2026-10-21T08:15"
        );
        assert_eq!(
            at_or_before(&hourly, "2026-10-22T00:10"),
            "2026-10-21T23:15"
        );
    }

    #[test]
    fn reads_a_slot_in_a_zone_and_an_instant_back() {
        // London is on summer time in October until the 25th.
        assert_eq!(
            instant_of(slot("2026-10-21T09:00"), &london()),
            utc("2026-10-21T08:00")
        );
        assert_eq!(
            local_of(utc("2026-10-21T08:00"), &london()).to_string(),
            "2026-10-21T09:00"
        );
        assert_eq!(
            instant_of(slot("2026-11-02T09:00"), &london()),
            utc("2026-11-02T09:00")
        );
        assert_eq!(
            instant_of(slot("2026-10-21T09:00"), &Zone::named("America/New_York")),
            utc("2026-10-21T13:00")
        );
    }

    #[test]
    fn runs_a_time_daylight_saving_skips_an_hour_later_and_one_it_repeats_the_first_time() {
        // London's clocks go forward at 1:00 on 29 March 2026: 1:30 never happens, so it comes at 2:30 summer time.
        assert_eq!(
            instant_of(slot("2026-03-29T01:30"), &london()),
            utc("2026-03-29T01:30")
        );
        assert_eq!(
            local_of(instant_of(slot("2026-03-29T01:30"), &london()), &london()).to_string(),
            "2026-03-29T02:30"
        );
        // They go back at 2:00 on 25 October 2026: 1:30 happens twice, and it comes the first time, on summer time.
        assert_eq!(
            instant_of(slot("2026-10-25T01:30"), &london()),
            utc("2026-10-25T00:30")
        );
    }

    #[test]
    fn brings_a_repeated_time_once() {
        let at_half_past = week(&[7], "01:30");
        // The first 1:30 has come by 0:45 UTC; at the second 1:30 (1:30 UTC), the next to come is a week on, not again.
        assert_eq!(
            last_come(&at_half_past, utc("2026-10-25T00:45"), &london(), 0).to_string(),
            "2026-10-25T01:30"
        );
        assert_eq!(
            next_to_come(&at_half_past, utc("2026-10-25T01:31"), &london(), 0).to_string(),
            "2026-11-01T01:30"
        );
    }

    #[test]
    fn says_which_slot_has_come_last_and_which_is_next() {
        let at = utc("2026-10-21T08:30"); // 9:30 in London
        assert_eq!(
            last_come(&weekdays(), at, &london(), 0).to_string(),
            "2026-10-21T09:00"
        );
        assert_eq!(
            next_to_come(&weekdays(), at, &london(), 0).to_string(),
            "2026-10-22T09:00"
        );
        // Before 9 in London, 9:00 hasn't come.
        let before = utc("2026-10-21T07:59");
        assert_eq!(
            last_come(&weekdays(), before, &london(), 0).to_string(),
            "2026-10-20T09:00"
        );
        assert_eq!(
            next_to_come(&weekdays(), before, &london(), 0).to_string(),
            "2026-10-21T09:00"
        );
    }

    #[test]
    fn counts_the_stagger_a_slot_comes_only_once_its_few_minutes_after_have_passed() {
        let stagger = 3 * 60_000;
        let come = |at: &str| last_come(&weekdays(), utc(at), &london(), stagger).to_string();
        assert_eq!(come("2026-10-21T08:02"), "2026-10-20T09:00");
        assert_eq!(come("2026-10-21T08:03"), "2026-10-21T09:00");
        assert_eq!(
            next_to_come(&weekdays(), utc("2026-10-21T08:02"), &london(), stagger).to_string(),
            "2026-10-21T09:00"
        );
    }

    #[test]
    fn keeps_nine_where_the_computer_is_a_day_the_clock_skips_comes_once_in_the_new_zone() {
        // Asleep in London on Tuesday evening, awake in New York: Wednesday's 9:00 is 9:00 there.
        let new_york = Zone::named("America/New_York");
        assert_eq!(
            next_to_come(&weekdays(), utc("2026-10-20T20:00"), &new_york, 0).to_string(),
            "2026-10-21T09:00"
        );
        assert_eq!(
            instant_of(slot("2026-10-21T09:00"), &new_york),
            utc("2026-10-21T13:00")
        );
    }

    #[test]
    fn lets_a_slot_start_late_by_half_the_time_to_the_next_at_most_twelve_hours() {
        // A weekday 9:00 runs until 14:00 at most, Friday's too.
        assert_eq!(
            window_of(&weekdays(), slot("2026-10-21T09:00"), &london()),
            12 * HOUR
        );
        assert_eq!(
            window_of(&weekdays(), slot("2026-10-23T09:00"), &london()),
            12 * HOUR
        );
        // An hourly one, half an hour.
        assert_eq!(
            window_of(&hourly(15), slot("2026-10-21T09:15"), &london()),
            HOUR / 2
        );
        // A Monday-only one, twelve hours still.
        assert_eq!(
            window_of(&week(&[1], "09:00"), slot("2026-10-19T09:00"), &london()),
            12 * HOUR
        );
    }

    #[test]
    fn staggers_each_automation_by_the_same_few_minutes_every_time() {
        let a = stagger_of("auto_0192f0a0000070008000000000000001");
        assert_eq!(stagger_of("auto_0192f0a0000070008000000000000001"), a);
        assert!(a <= i64::try_from(MOST_STAGGER.as_millis()).unwrap());
        let spread: std::collections::HashSet<i64> = (0..40)
            .map(|i| stagger_of(&format!("auto_{i:0>32}")))
            .collect();
        assert!(spread.len() > 10);
    }

    #[test]
    fn reads_and_writes_slots_and_schedules_as_the_contract_does() {
        assert_eq!(slot("2026-10-21T09:05").to_string(), "2026-10-21T09:05");
        for not in [
            "2026-10-21T24:00",
            "2026-02-30T09:00",
            "2026-10-21 09:00",
            "2026-10-21T9:00",
            "+026-10-21T09:00",
        ] {
            assert!(not.parse::<Slot>().is_err(), "{not} isn't a slot");
        }
        let schedule = r#"{"every":"week","days":[1,7],"at":"09:30"}"#;
        let read: TimedSchedule = serde_json::from_str(schedule).unwrap();
        assert_eq!(serde_json::to_string(&read).unwrap(), schedule);
        assert_eq!(
            serde_json::to_string(&hourly(5)).unwrap(),
            r#"{"every":"hour","minute":5}"#
        );
        for not in [
            r#"{"every":"week","days":[],"at":"09:00"}"#,
            r#"{"every":"week","days":[8],"at":"09:00"}"#,
            r#"{"every":"week","days":[1],"at":"24:00"}"#,
            r#"{"every":"week","days":[1],"at":"9:00"}"#,
            r#"{"every":"hour","minute":60}"#,
            r#"{"every":"pullRequestOpened"}"#,
        ] {
            assert!(
                serde_json::from_str::<TimedSchedule>(not).is_err(),
                "{not} isn't a timed schedule"
            );
        }
    }

    #[test]
    fn reads_a_zone_as_the_typescript_does() {
        // An offset, as Effect's DateTime reads one; a name whatever its case; anything else as UTC.
        assert_eq!(
            instant_of(slot("2026-01-01T09:00"), &Zone::named("+05:30")),
            utc("2026-01-01T03:30")
        );
        assert_eq!(
            instant_of(slot("2026-01-01T09:00"), &Zone::named("GMT-0300")),
            utc("2026-01-01T12:00")
        );
        assert_eq!(
            instant_of(slot("2026-01-01T09:00"), &Zone::named("GMT+5")),
            utc("2026-01-01T09:00")
        );
        assert_eq!(
            instant_of(slot("2026-07-01T09:00"), &Zone::named("europe/london")),
            utc("2026-07-01T08:00")
        );
        assert_eq!(
            instant_of(slot("2026-07-01T09:00"), &Zone::named("Not/AZone")),
            utc("2026-07-01T09:00")
        );
        assert_eq!(
            local_of(utc("2026-07-01T09:00"), &Zone::named("Not/AZone")).to_string(),
            "2026-07-01T09:00"
        );
        assert_eq!(Zone::named("europe/london").name(), "europe/london");
        // Before the epoch, an instant with seconds is in the minute it is in.
        assert_eq!(
            local_of(-1, &Zone::named("UTC")).to_string(),
            "1969-12-31T23:59"
        );
        assert_eq!(
            local_of(-1, &Zone::named("+00:00")).to_string(),
            "1969-12-31T23:59"
        );
    }
}
