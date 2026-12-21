//! `setup/ProjectPulse/pulse.ts`: what the head of a project's General draws, worked out from what it is given: half a
//! year of its merged work as a grid, a square a day and a column a week, Monday at the top, the last column ending
//! today; and the order its inks go round the strip under it.
//!
//! The grid's squares are mixed in `oklch` (`color-mix(in oklch, …)`), which the engine's CSS reader doesn't mix: it
//! is mixed here ([`mix_oklch`]) and the square is given its colour as an inline style.

use althar_kit::foundations::ProjectInk;
use jiff::{ToSpan as _, civil::Date};
use serde::Deserialize;

/// How many weeks the grid shows: this one and the 25 before it.
pub const PULSE_WEEKS: usize = 26;

/// How many tasks merged on a day, as the project's pulse is read: only the days some merged on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PulseDay {
    /// `YYYY-MM-DD`, the workspace's day.
    pub day: String,
    pub merged: u32,
}

/// A square of the grid: its day, and how many merged on it, `None` while that isn't known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PulseCell {
    pub at: Date,
    pub merged: Option<u32>,
    /// 0 for none (or not known), up to 4 for the most.
    pub level: u8,
}

/// A column of the grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PulseWeek {
    /// Its Monday, `YYYY-MM-DD`.
    pub monday: String,
    /// The first of the month that falls in it, if one does.
    pub month: Option<Date>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PulseGrid {
    /// Every day from the first column's Monday to today, oldest first.
    pub cells: Vec<PulseCell>,
    pub weeks: Vec<PulseWeek>,
    /// What merged on the grid's days, `None` while that isn't known.
    pub total: Option<u32>,
    /// The cell of the day the most merged on, the first of them; `None` where none did or it isn't known.
    pub busiest: Option<usize>,
}

/// A day as the workspace keeps it, `YYYY-MM-DD`.
pub fn day_of(at: Date) -> String {
    format!("{:04}-{:02}-{:02}", at.year(), at.month(), at.day())
}

/// How dark a day's square is: none, one, two or three, four or five, more.
pub fn level_of(merged: u32) -> u8 {
    match merged {
        0 => 0,
        1 => 1,
        2 | 3 => 2,
        4 | 5 => 3,
        _ => 4,
    }
}

/// The grid ending `today`, its squares filled from `days`, or left empty while they are `None`.
pub fn pulse_grid(days: Option<&[PulseDay]>, today: Date) -> PulseGrid {
    // Days back to this week's Monday, then 25 whole weeks before it.
    let into_week = today.weekday().to_monday_zero_offset() as usize;
    let count = (PULSE_WEEKS - 1) * 7 + into_week + 1;
    let cells: Vec<PulseCell> = (0..count)
        .map(|index| {
            let at = today
                .checked_sub(((count - 1 - index) as i64).days())
                .unwrap_or(today);
            let merged = days.map(|days| {
                let day = day_of(at);
                days.iter()
                    .find(|one| one.day == day)
                    .map_or(0, |one| one.merged)
            });
            PulseCell {
                at,
                merged,
                level: level_of(merged.unwrap_or(0)),
            }
        })
        .collect();
    let weeks = (0..PULSE_WEEKS)
        .map(|week| {
            let seven = &cells[week * 7..(week * 7 + 7).min(cells.len())];
            PulseWeek {
                monday: day_of(seven.first().map_or(today, |one| one.at)),
                month: seven.iter().find(|one| one.at.day() == 1).map(|one| one.at),
            }
        })
        .collect();
    if days.is_none() {
        return PulseGrid {
            cells,
            weeks,
            total: None,
            busiest: None,
        };
    }
    let total = cells.iter().map(|one| one.merged.unwrap_or(0)).sum();
    let mut busiest: Option<usize> = None;
    for (index, one) in cells.iter().enumerate() {
        let best = busiest.map_or(0, |best| cells[best].merged.unwrap_or(0));
        if one.merged.unwrap_or(0) > best {
            busiest = Some(index);
        }
    }
    PulseGrid {
        cells,
        weeks,
        total: Some(total),
        busiest,
    }
}

/// Where the count says it starts: when the project was made, or the grid's first day where it was made before that.
pub fn counted_from(grid: &PulseGrid, made: Option<Date>, today: Date) -> Date {
    let first = grid.cells.first().map_or(today, |one| one.at);
    match made {
        Some(made) if made > first => made,
        _ => first,
    }
}

/// The inks round the strip, by hue: from rose through the earths and greens to the blues and plum, and round to rose.
pub const INK_WHEEL: [ProjectInk; 12] = [
    ProjectInk::Rose,
    ProjectInk::Brick,
    ProjectInk::Clay,
    ProjectInk::Umber,
    ProjectInk::Sand,
    ProjectInk::Ochre,
    ProjectInk::Olive,
    ProjectInk::Moss,
    ProjectInk::Teal,
    ProjectInk::Slate,
    ProjectInk::Indigo,
    ProjectInk::Plum,
];

/// The months' short names as `Intl.DateTimeFormat('en-GB', { month: 'short' })` says them.
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec",
];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// A month's short name: Jun.
pub fn month_name(at: Date) -> String {
    MONTHS[at.month() as usize - 1].to_owned()
}

/// A month's name, and its year where that isn't this one's: Jun 2025.
pub fn since_name(at: Date, today: Date) -> String {
    if at.year() == today.year() {
        month_name(at)
    } else {
        format!("{} {}", month_name(at), at.year())
    }
}

/// A day as the grid says it: Fri 30 Oct.
pub fn day_name(at: Date) -> String {
    format!(
        "{} {} {}",
        WEEKDAYS[at.weekday().to_monday_zero_offset() as usize],
        at.day(),
        month_name(at)
    )
}

fn linear(channel: f32) -> f32 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn gamma(channel: f32) -> f32 {
    if channel <= 0.0031308 {
        channel * 12.92
    } else {
        1.055 * channel.powf(1. / 2.4) - 0.055
    }
}

/// A colour's lightness, chroma and hue (degrees) in OKLCH, from its sRGB channels.
fn to_oklch([r, g, b]: [f32; 3]) -> [f32; 3] {
    let (r, g, b) = (linear(r), linear(g), linear(b));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let lightness = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    let chroma = a.hypot(b);
    let hue = b.atan2(a).to_degrees().rem_euclid(360.);
    [lightness, chroma, hue]
}

fn from_oklch([lightness, chroma, hue]: [f32; 3]) -> [f32; 3] {
    let (a, b) = (
        chroma * hue.to_radians().cos(),
        chroma * hue.to_radians().sin(),
    );
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let r = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s;
    let g = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s;
    let b = -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s;
    [r, g, b].map(|channel| gamma(channel).clamp(0., 1.))
}

/// `color-mix(in oklch, first share%, second)`, both opaque: the colours' lightness and chroma as they stand between,
/// and their hue by the shorter way round.
pub fn mix_oklch(first: [f32; 3], share: f32, second: [f32; 3]) -> [f32; 3] {
    let (one, two) = (to_oklch(first), to_oklch(second));
    let to = 1. - share;
    let (mut from_hue, mut to_hue) = (one[2], two[2]);
    // Where one has no hue of its own (it is grey), it takes the other's.
    if one[1] < 0.01 {
        from_hue = to_hue;
    } else if two[1] < 0.01 {
        to_hue = from_hue;
    }
    let shorter = to_hue - from_hue;
    let shorter = if shorter > 180. {
        shorter - 360.
    } else if shorter < -180. {
        shorter + 360.
    } else {
        shorter
    };
    from_oklch([
        one[0] + (two[0] - one[0]) * to,
        one[1] + (two[1] - one[1]) * to,
        (from_hue + shorter * to).rem_euclid(360.),
    ])
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn days() -> Vec<PulseDay> {
        vec![
            PulseDay {
                day: "2026-12-10".into(),
                merged: 3,
            },
            PulseDay {
                day: "2026-10-30".into(),
                merged: 8,
            },
            PulseDay {
                day: "2026-11-02".into(),
                merged: 8,
            },
        ]
    }

    #[test]
    fn a_square_is_darker_the_more_merged() {
        let levels: Vec<u8> = [0, 1, 2, 3, 4, 5, 6, 40].map(level_of).to_vec();
        assert_eq!(levels, [0, 1, 2, 2, 3, 3, 4, 4]);
    }

    #[test]
    fn the_grid_ends_today_and_starts_on_a_monday() {
        // A Thursday: three days into its week, so 25 whole weeks and four days.
        let grid = pulse_grid(Some(&days()), date(2026, 12, 10));
        assert_eq!(grid.cells.len(), 179);
        assert_eq!(
            grid.cells.last().map(|one| one.at),
            Some(date(2026, 12, 10))
        );
        assert_eq!(grid.cells[0].at, date(2026, 6, 15));
        assert_eq!(grid.weeks.len(), PULSE_WEEKS);
        assert_eq!(grid.weeks[0].monday, "2026-06-15");
    }

    #[test]
    fn a_week_names_the_month_that_starts_in_it() {
        let grid = pulse_grid(Some(&days()), date(2026, 12, 10));
        let months: Vec<String> = grid
            .weeks
            .iter()
            .filter_map(|week| week.month.map(month_name))
            .collect();
        assert_eq!(months, ["Jul", "Aug", "Sept", "Oct", "Nov", "Dec"]);
    }

    #[test]
    fn what_merged_is_counted_and_the_first_busiest_day_found() {
        let grid = pulse_grid(Some(&days()), date(2026, 12, 10));
        assert_eq!(grid.total, Some(19));
        let busiest = grid.busiest.map(|at| grid.cells[at].at);
        assert_eq!(busiest, Some(date(2026, 10, 30)));
    }

    #[test]
    fn while_it_is_not_read_nothing_is_counted() {
        let grid = pulse_grid(None, date(2026, 12, 10));
        assert_eq!(grid.total, None);
        assert_eq!(grid.busiest, None);
        assert!(
            grid.cells
                .iter()
                .all(|one| one.merged.is_none() && one.level == 0)
        );
    }

    #[test]
    fn the_count_starts_when_the_project_was_made_within_the_grid() {
        let grid = pulse_grid(Some(&days()), date(2026, 12, 10));
        let today = date(2026, 12, 10);
        assert_eq!(
            counted_from(&grid, Some(date(2026, 11, 18)), today),
            date(2026, 11, 18)
        );
        assert_eq!(
            counted_from(&grid, Some(date(2025, 3, 4)), today),
            date(2026, 6, 15)
        );
        assert_eq!(counted_from(&grid, None, today), date(2026, 6, 15));
    }

    #[test]
    fn days_and_months_are_said_as_en_gb_says_them() {
        assert_eq!(day_name(date(2026, 10, 30)), "Fri 30 Oct");
        assert_eq!(day_name(date(2026, 12, 7)), "Mon 7 Dec");
        assert_eq!(since_name(date(2026, 6, 15), date(2026, 12, 10)), "Jun");
        assert_eq!(
            since_name(date(2025, 9, 1), date(2026, 12, 10)),
            "Sept 2025"
        );
    }

    #[test]
    fn the_wheel_holds_every_ink_once() {
        let mut inks: Vec<&str> = INK_WHEEL.iter().map(|ink| ink.as_str()).collect();
        inks.sort_unstable();
        inks.dedup();
        assert_eq!(inks.len(), ProjectInk::ALL.len());
    }

    #[test]
    fn a_mix_of_a_colour_with_itself_is_that_colour() {
        let teal = [0.184, 0.435, 0.478];
        let mixed = mix_oklch(teal, 0.5, teal);
        for (a, b) in mixed.iter().zip(teal) {
            assert!((a - b).abs() < 0.01);
        }
    }
}
