//! The sums behind what turns used of an account (packages/runtime/src/read/usage/spending.ts): the share of a plan's week,
//! and dollars at list prices.
//!
//! A week's share is an estimate. Each time an account's week moves, the store keeps the reading (`plan_usage_weeks`); the
//! rise between two readings is put on the turns that ran on the account between them, by their tokens.

use althar_kit::js;
use althar_rt_place::agents::models::facts::Price;
use serde_json::Value;

use crate::json::parse;

/// A turn as a share reads it: when it ran, its tokens, and whether it is one of those asked about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurnSpan {
    pub from: f64,
    pub to: f64,
    pub tokens: f64,
    pub ours: bool,
}

/// A reading of an account's week.
#[derive(Clone, Debug, PartialEq)]
pub struct WeekReading {
    pub at: f64,
    pub used_percent: f64,
    pub resets_at: Option<String>,
}

impl WeekReading {
    fn resets(&self) -> Option<f64> {
        let at = js::date_parse(self.resets_at.as_deref()?)?;
        Some(at as f64)
    }
}

/// Past this, two readings are far apart: only the part of the stretch between them the turns ran in counts.
const LONG_STRETCH: f64 = 30.0 * 60_000.0;

/// How far a week's reset time must move on for a new week. The plan's sources give it to the millisecond, and not always
/// the same one, and a window recomputed as it rolls may shift it by hours; a new week moves it on by days.
const NEW_WEEK: f64 = 24.0 * 60.0 * 60_000.0;

/// How far a week's use must drop, where its reset time is unknown, for a new week: the sources round it differently (24
/// then 23 a minute later).
const NEW_WEEK_DROP: f64 = 5.0;

/// How long the turns ran within a stretch, overlaps counted once.
fn covered(turns: &[TurnSpan], from: f64, to: f64) -> f64 {
    let spans = turns
        .iter()
        .map(|turn| (turn.from.max(from), turn.to.min(to)));
    let mut spans: Vec<(f64, f64)> = spans.filter(|(start, end)| end > start).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut total, mut reach) = (0.0, from);
    for (start, end) in spans {
        if end > reach {
            total += end - start.max(reach);
            reach = end;
        }
    }
    total
}

/// The part of a rise between two readings that is ours: by the tokens of the turns that ran then, by their time where
/// none said any.
fn share(turns: &[TurnSpan], from: f64, to: f64) -> f64 {
    let (mut ours, mut all, mut ours_by_time, mut all_by_time) = (0.0, 0.0, 0.0, 0.0);
    for turn in turns {
        let overlap = turn.to.min(to) - turn.from.max(from);
        if overlap <= 0.0 {
            continue;
        }
        let tokens = turn.tokens * (overlap / (turn.to - turn.from).max(1.0));
        all += tokens;
        all_by_time += overlap;
        if turn.ours {
            ours += tokens;
            ours_by_time += overlap;
        }
    }
    if all > 0.0 {
        ours / all
    } else if all_by_time > 0.0 {
        ours_by_time / all_by_time
    } else {
        0.0
    }
}

/// The points of a week the turns asked about took: each rise between two readings, shared among the turns that ran then.
/// Within a week only a rise past its highest reading yet counts, so a reading that dips and climbs back adds nothing. A
/// week started again when its reset time moved on by a day or more, or, where that's unknown, its use dropped by more than
/// rounding; it then rose by all the later reading says. Never more than the week says at the last reading. None with no
/// reading at all.
pub fn took_of(all: &[WeekReading], turns: &[TurnSpan]) -> Option<f64> {
    // A week only moves on: a reading whose reset is well before one already read is another window's, and is left out.
    let mut latest = f64::NEG_INFINITY;
    let readings: Vec<&WeekReading> = (all.iter())
        .filter(|reading| match reading.resets() {
            Some(resets) if resets < latest - NEW_WEEK => false,
            Some(resets) => {
                latest = latest.max(resets);
                true
            }
            None => true,
        })
        .collect();
    let (first, last) = (readings.first()?, readings.last()?);
    let mut took = 0.0;
    let mut highest = first.used_percent;
    let mut week_resets = first.resets();
    for (before, after) in readings.iter().zip(readings.iter().skip(1)) {
        let resets = after.resets();
        let started_again = match (resets, week_resets) {
            (Some(resets), Some(week)) => resets - week >= NEW_WEEK,
            _ => after.used_percent < before.used_percent - NEW_WEEK_DROP,
        };
        // The new week's reset is the first one read in it, so a known one after an unknown one doesn't start it twice.
        if started_again || week_resets.is_none() {
            week_resets = resets;
        }
        if started_again {
            highest = 0.0;
        }
        let rise = after.used_percent - highest;
        if rise > 0.0 {
            highest = after.used_percent;
        }
        let stretch = after.at - before.at;
        if rise <= 0.0 || stretch <= 0.0 {
            continue;
        }
        let share = share(turns, before.at, after.at);
        if share == 0.0 {
            continue;
        }
        let counted = if stretch <= LONG_STRETCH {
            1.0
        } else {
            (covered(turns, before.at, after.at) / stretch).min(1.0)
        };
        took += rise * share * counted;
    }
    Some(took.min(last.used_percent))
}

/// The readings that bound the turns: the last at or before the first began, to the first at or after the last ended.
pub fn bounding(readings: &[WeekReading], from: f64, to: f64) -> &[WeekReading] {
    let first = readings.iter().rposition(|reading| reading.at <= from);
    let last = readings.iter().position(|reading| reading.at >= to);
    let end = last.map_or(readings.len(), |last| last + 1);
    readings.get(first.unwrap_or(0)..end).unwrap_or(&[])
}

/// What a turn's usage says of its tokens.
pub fn tokens_in(usage: Option<&str>) -> f64 {
    let usage = usage.map(parse).unwrap_or_default();
    number(&usage, "totalTokens")
}

fn number(usage: &Value, key: &str) -> f64 {
    usage.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// A cache read where the list gives no price: a tenth of an input token, as the makers price theirs.
const CACHE_READ: f64 = 0.1;

/// A turn's tokens at list prices, dollars per million: none where the model has none.
pub fn at_list_prices(usage: Option<&str>, price: Option<Price>) -> Option<f64> {
    let price = price?;
    let usage = usage.map(parse).unwrap_or_default();
    let tokens = |key| number(&usage, key);
    let cached = price.cache_read.unwrap_or(price.input * CACHE_READ);
    // Thinking is billed as output; ACP's input counts what wasn't read from the cache.
    let sum = tokens("inputTokens") * price.input
        + tokens("cachedWriteTokens") * price.input
        + (tokens("outputTokens") + tokens("thoughtTokens")) * price.output
        + tokens("cachedReadTokens") * cached;
    Some(sum / 1e6)
}

/// A session as its dollars read.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionSpend {
    /// What its agent said the turns asked about cost.
    Said(f64),
    /// Each turn at list prices, none where unpriced.
    Turns(Vec<Option<f64>>),
}

/// The dollars of an account's sessions, and whether any was priced at list prices rather than said by its agent. One
/// session nothing priced leaves the whole unknown: a sum without it would read as all of it.
pub fn spent_of(sessions: &[SessionSpend]) -> (Option<f64>, bool) {
    let (mut spent, mut estimated) = (Some(0.0), false);
    for session in sessions {
        match session {
            SessionSpend::Said(said) => spent = spent.map(|spent| spent + said),
            SessionSpend::Turns(turns) => {
                estimated = true;
                for priced in turns {
                    spent = spent.zip(*priced).map(|(spent, priced)| spent + priced);
                }
            }
        }
    }
    (spent, estimated)
}
