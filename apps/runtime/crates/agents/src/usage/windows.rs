//! What a plan's windows come to: which each is by its length, how much of it is left, and the tightest.

use serde_json::Value;

use super::{UsageWindow, WindowKind};
use crate::dates;

fn near(minutes: f64, of: f64) -> bool {
    (minutes - of).abs() <= of * 0.1
}

/// A window's kind from its length: never from whether the agent calls it primary or secondary.
pub fn window_kind(minutes: Option<f64>) -> WindowKind {
    const DAY: f64 = 24.0 * 60.0;
    match minutes {
        Some(minutes) if near(minutes, 5.0 * 60.0) => WindowKind::FiveHour,
        Some(minutes) if near(minutes, 7.0 * DAY) => WindowKind::Weekly,
        Some(minutes) if (28.0 * DAY..=31.0 * DAY).contains(&minutes) => WindowKind::Monthly,
        _ => WindowKind::Other,
    }
}

/// How much of the window is left, 0 to 100.
pub fn left_of(window: &UsageWindow) -> f64 {
    (100.0 - window.used_percent).clamp(0.0, 100.0)
}

/// Whether work stops once the window runs out, so it steers work: not money spent past the plan, nor a window work goes
/// on past.
pub fn stops_work(window: &UsageWindow) -> bool {
    window.spend != Some(true) && window.soft != Some(true)
}

/// The window with the least left, of those that limit a model (only those that limit every model, where none is named):
/// one whose reset has passed has started again, and one work doesn't stop at is no room in the plan, so neither counts.
/// None where none is left to go by.
pub fn tightest_window<'a>(
    windows: &'a [UsageWindow],
    now: i64,
    model: Option<&str>,
) -> Option<&'a UsageWindow> {
    let named = model.map(str::to_lowercase);
    let ahead = |window: &&UsageWindow| match &window.resets_at {
        None => true,
        Some(at) => dates::date_parse(at).is_some_and(|at| at > now),
    };
    let limits = |window: &&UsageWindow| match (&window.model, &named) {
        (None, _) => true,
        (Some(model), Some(named)) => named.contains(model.as_str()),
        (Some(_), None) => false,
    };
    let counted = windows
        .iter()
        .filter(|window| stops_work(window))
        .filter(ahead)
        .filter(limits);
    counted.reduce(|tightest, window| {
        if left_of(window) < left_of(tightest) {
            window
        } else {
            tightest
        }
    })
}

/// An answer that isn't the shape its provider documents, and what is odd in it: a fault, never "no windows".
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Unrecognized(pub &'static str);

const NO_DATE: Unrecognized = Unrecognized("a reset time that is no date");
pub(super) const NO_USE: Unrecognized = Unrecognized("a window without a use");

/// A field that says something: neither absent nor null.
pub(super) fn said(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| !value.is_null())
}

/// A time given in epoch seconds, absent as none; one that is no date at all is unrecognized.
pub(super) fn iso_seconds(seconds: Option<&Value>) -> Result<Option<String>, Unrecognized> {
    let Some(seconds) = said(seconds) else {
        return Ok(None);
    };
    seconds.as_f64().map(iso_of).ok_or(NO_DATE)?.map(Some)
}

fn iso_of(seconds: f64) -> Result<String, Unrecognized> {
    // Past what a whole number holds it is held at the end of them, which is no date either.
    dates::iso((seconds * 1000.0) as i64).ok_or(NO_DATE)
}

/// A time given as ISO 8601, or epoch seconds, or epoch milliseconds past 1e10; absent as none, anything else
/// unrecognized.
pub(super) fn iso_time(value: Option<&Value>) -> Result<Option<String>, Unrecognized> {
    match said(value) {
        None => Ok(None),
        Some(Value::String(text)) if text.is_empty() => Ok(None),
        Some(Value::String(text)) => {
            let at = dates::date_parse(text).ok_or(NO_DATE)?;
            dates::iso(at).map(Some).ok_or(NO_DATE)
        }
        Some(value) => {
            let at = value.as_f64().ok_or(NO_DATE)?;
            iso_of(if at > 1e10 { at / 1000.0 } else { at }).map(Some)
        }
    }
}
