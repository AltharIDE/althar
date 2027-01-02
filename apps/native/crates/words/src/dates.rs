//! Dates and times as the web app's `Intl` writes them, in the locale dates are written in: the system's while the words
//! are English (`datesIn`), so its regional formats hold, as "5 Dec, 20:07" in Britain is "Dec 5, 8:07 PM" in America.
//!
//! The system's is Chromium's reading of it: the languages the person reads in, not `LC_TIME`, and only a locale Electron
//! ships. Held to what Chromium writes in each of them by `tests/dates.rs`.

use std::sync::{LazyLock, RwLock};

use jiff::civil::{Date, Time};

/// How a locale writes its dates, a line of `dates.tsv` (written from Electron's own by `scripts/dates.ts`).
struct Written {
    tag: &'static str,
    digits: Vec<char>,
    calendar: &'static str,
    /// A day with its short month, its long month, and its year too, by month.
    months: [Vec<&'static str>; 3],
    /// The weekdays from Monday, short and long.
    weekdays: [Vec<&'static str>; 2],
    hours: Vec<&'static str>,
}

/// The locales Electron ships, one of which Chromium writes dates in.
static SHIPPED: LazyLock<Vec<Written>> = LazyLock::new(|| {
    include_str!("dates.tsv")
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let (tag, digits, calendar) = (parts.next()?, parts.next()?, parts.next()?);
            let mut list = || Some(parts.next()?.split('|').collect::<Vec<_>>());
            Some(Written {
                tag,
                digits: digits.chars().collect(),
                calendar,
                months: [list()?, list()?, list()?],
                weekdays: [list()?, list()?],
                hours: list()?,
            })
        })
        .collect()
});

/// The locale dates are written in until the app says: the words' own.
const FIRST: &str = "en-GB";

static WRITTEN_IN: RwLock<&'static str> = RwLock::new(FIRST);

/// The locale dates and times are written in.
pub fn written_in() -> &'static str {
    *WRITTEN_IN
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Writes dates and times in a locale from now on; one that isn't shipped changes nothing.
pub fn write_in(tag: &str) {
    if let Some(shipped) = SHIPPED.iter().find(|one| one.tag == tag) {
        *WRITTEN_IN
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = shipped.tag;
    }
}

/// The shipped locale Chromium takes for the system's languages, most preferred first (`l10n_util::GetApplicationLocale`):
/// the first there is one for, by its region where it has one of its own; American English where there is none.
pub fn shipped_for(system: &[&str]) -> &'static str {
    system
        .iter()
        .find_map(|tag| shipped(tag))
        .unwrap_or("en-US")
}

fn shipped(tag: &str) -> Option<&'static str> {
    let held = |wanted: &str| {
        SHIPPED
            .iter()
            .map(|one| one.tag)
            .find(|one| one.eq_ignore_ascii_case(wanted))
    };
    if let Some(one) = held(tag) {
        return Some(one);
    }
    let mut parts = tag.split('-');
    let language = parts.next().unwrap_or_default().to_ascii_lowercase();
    let rest: Vec<String> = parts.map(str::to_ascii_uppercase).collect();
    let within = |regions: &[&str]| rest.iter().any(|part| regions.contains(&part.as_str()));
    let wanted = match language.as_str() {
        "en" if rest.is_empty() || within(&["LR", "PH"]) => "en-US",
        "en" => "en-GB",
        "es" if rest.is_empty() => "es",
        "es" => "es-419",
        "pt" if rest.is_empty() => "pt-BR",
        "pt" => "pt-PT",
        "zh" if within(&["HK", "MO", "HANT"]) => "zh-TW",
        "zh" => "zh-CN",
        "no" => "nb",
        "tl" => "fil",
        "iw" => "he",
        "in" => "id",
        other => return held(other),
    };
    held(wanted)
}

/// What of a day is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    /// 5 Dec (`day: 'numeric', month: 'short'`).
    Month,
    /// 5 December (`month: 'long'`).
    LongMonth,
    /// 5 December 2026 (`month: 'long', year: 'numeric'`).
    LongMonthYear,
    /// Sat (`weekday: 'short'`).
    Weekday,
    /// Saturday (`weekday: 'long'`).
    LongWeekday,
}

/// A day of the calendar, as the locale writes `what` of it.
pub fn day(at: Date, what: Day) -> String {
    day_in(written_in(), at, what)
}

/// The same, in a locale of its own.
pub fn day_in(tag: &str, at: Date, what: Day) -> String {
    let locale = written(tag);
    let form = match what {
        Day::Month => 0,
        Day::LongMonth => 1,
        Day::LongMonthYear => 2,
        Day::Weekday | Day::LongWeekday => {
            let week = &locale.weekdays[usize::from(what == Day::LongWeekday)];
            let from_monday = at.weekday().to_monday_zero_offset();
            return week[from_monday as usize].to_owned();
        }
    };
    let (year, month, day) = match locale.calendar {
        "persian" => persian(at),
        calendar => {
            let since = if calendar == "buddhist" { 543 } else { 0 };
            (
                i32::from(at.year()) + since,
                at.month() as usize,
                i32::from(at.day()),
            )
        }
    };
    locale.months[form][month - 1]
        .replace("{dd}", &locale.number(&format!("{day:02}")))
        .replace("{d}", &locale.number(&day.to_string()))
        .replace("{y}", &locale.number(&year.to_string()))
}

/// A time of day, as the locale's clock says it (`hour: 'numeric', minute: '2-digit'`): 20:07, or 8:07 PM.
pub fn time(at: Time) -> String {
    time_in(written_in(), at)
}

/// The same, in a locale of its own.
pub fn time_in(tag: &str, at: Time) -> String {
    let locale = written(tag);
    let minute = locale.number(&format!("{:02}", at.minute()));
    locale.hours[at.hour() as usize].replace("{m}", &minute)
}

fn written(tag: &str) -> &'static Written {
    let one = |tag: &str| SHIPPED.iter().find(|one| one.tag == tag);
    one(tag).or_else(|| one(FIRST)).unwrap_or(&SHIPPED[0])
}

impl Written {
    /// A number in the locale's own digits.
    fn number(&self, said: &str) -> String {
        said.chars()
            .map(|one| match one.to_digit(10) {
                Some(digit) => self.digits[digit as usize],
                None => one,
            })
            .collect()
    }
}

/// The year, month and day of the Persian calendar, by its rule of eight leap years in 33, which holds from 1799 to 2256.
fn persian(at: Date) -> (i32, usize, i32) {
    // Days since 1 Farvardin 1.
    let epoch = jiff::civil::date(622, 3, 21);
    let days = (at - epoch).get_days();
    let start = |year: i32| 365 * (year - 1) + (8 * year + 21).div_euclid(33);
    let mut year = 1 + (33 * days + 3).div_euclid(12_053);
    while start(year) > days {
        year -= 1;
    }
    while start(year + 1) <= days {
        year += 1;
    }
    let within = days - start(year);
    // Six months of 31 days, then of 30.
    let (month, day) = if within < 186 {
        (within / 31, within % 31)
    } else {
        (6 + (within - 186) / 30, (within - 186) % 30)
    };
    (year, month as usize + 1, day + 1)
}
