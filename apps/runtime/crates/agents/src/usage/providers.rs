//! What each provider's usage URL answers, as the plan's windows.

use althar_kit::js::patterns;
use serde_json::Value;

use super::windows::{NO_USE, Unrecognized, iso_seconds, iso_time, said, window_kind};
use super::{UsageWindow, WindowKind};
use crate::json::{fields, number_of};

patterns! {
    SECONDS = new(r"SECOND");
    MINUTES = new(r"MINUTE");
    HOURS = new(r"HOUR");
    DAYS = new(r"DAY");
}

type Windows = Result<Vec<UsageWindow>, Unrecognized>;

pub(super) fn percent(used: f64) -> f64 {
    used.clamp(0.0, 100.0)
}

/// One of Claude's windows: `utilization` (or `used_percentage`), 0 to 100, and `resets_at`. None where the plan has
/// none.
fn claude_window(
    raw: Option<&Value>,
    window: UsageWindow,
) -> Result<Option<UsageWindow>, Unrecognized> {
    let Some(raw) = said(raw) else {
        return Ok(None);
    };
    let entry = fields(Some(raw)).ok_or(NO_USE)?;
    let share = ["utilization", "used_percentage", "percent"];
    let used = share.iter().find_map(|name| number_of(entry.get(*name)));
    Ok(Some(UsageWindow {
        used_percent: percent(used.ok_or(NO_USE)?),
        resets_at: iso_time(entry.get("resets_at"))?,
        ..window
    }))
}

/// A week of one model's.
fn week_of(label: &str, model: &str) -> UsageWindow {
    UsageWindow {
        label: Some(label.to_owned()),
        model: Some(model.to_owned()),
        ..UsageWindow::new(WindowKind::Weekly, 0.0)
    }
}

/// `name.charAt(0).toUpperCase() + name.slice(1)`: a first letter of two halves stays as it is.
pub(crate) fn capitalized(name: &str) -> String {
    let mut letters = name.chars();
    match letters.next() {
        Some(first) if first.len_utf16() == 1 => first.to_uppercase().chain(letters).collect(),
        _ => name.to_owned(),
    }
}

/// The windows in Claude's usage answer (`/api/oauth/usage`): five hours and a week, a model's own week where its plan
/// has one (`seven_day_opus`, or a scoped entry in `limits`), and extra usage, money past the plan, where it is turned
/// on. An answer with neither the five hours nor the week is not one Althar knows.
pub fn claude_usage_windows(answer: &Value) -> Windows {
    let body = fields(Some(answer));
    let known = |body: &&crate::json::Fields| {
        body.contains_key("five_hour") || body.contains_key("seven_day")
    };
    let body = body
        .filter(known)
        .ok_or(Unrecognized("no five hours or week"))?;
    let plain = |kind| UsageWindow::new(kind, 0.0);
    let own = [
        claude_window(body.get("five_hour"), plain(WindowKind::FiveHour))?,
        claude_window(body.get("seven_day"), plain(WindowKind::Weekly))?,
        claude_window(body.get("seven_day_opus"), week_of("Opus", "opus"))?,
        claude_window(body.get("seven_day_sonnet"), week_of("Sonnet", "sonnet"))?,
    ];
    let mut windows: Vec<UsageWindow> = own.into_iter().flatten().collect();
    let limits = body.get("limits").and_then(Value::as_array);
    for limit in limits.into_iter().flatten() {
        let name = limit.pointer("/scope/model/display_name");
        let Some(name) = name.and_then(Value::as_str).filter(|name| !name.is_empty()) else {
            continue;
        };
        let scoped = limit.get("kind").and_then(Value::as_str) == Some("weekly_scoped");
        if !scoped || limit.get("is_active") == Some(&Value::Bool(false)) {
            continue;
        }
        let label = capitalized(name);
        if windows
            .iter()
            .any(|window| window.label.as_ref() == Some(&label))
        {
            continue;
        }
        windows.extend(claude_window(
            Some(limit),
            week_of(&label, &name.to_lowercase()),
        )?);
    }
    let extra = fields(body.get("extra_usage"));
    let on = extra.filter(|extra| extra.get("is_enabled") == Some(&Value::Bool(true)));
    if let Some(spent) = on.and_then(|extra| number_of(extra.get("utilization"))) {
        windows.push(UsageWindow {
            label: Some("Extra usage".to_owned()),
            spend: Some(true),
            ..UsageWindow::new(WindowKind::Other, percent(spent))
        });
    }
    Ok(windows)
}

fn chat_gpt_window(raw: Option<&Value>) -> Result<Option<UsageWindow>, Unrecognized> {
    let Some(raw) = said(raw) else {
        return Ok(None);
    };
    let window = fields(Some(raw)).ok_or(NO_USE)?;
    let used = number_of(window.get("used_percent")).ok_or(NO_USE)?;
    let minutes = number_of(window.get("limit_window_seconds")).map(|seconds| seconds / 60.0);
    Ok(Some(UsageWindow {
        minutes,
        resets_at: iso_seconds(window.get("reset_at"))?,
        ..UsageWindow::new(window_kind(minutes), percent(used))
    }))
}

/// The windows in ChatGPT's usage answer (`wham/usage`), as Codex's own sign-in reads it. Slots are not durations: each is
/// classified by its length.
pub fn chat_gpt_usage_windows(answer: &Value) -> Windows {
    let limits = fields(answer.get("rate_limit")).ok_or(Unrecognized("no rate limit"))?;
    let slots = [
        chat_gpt_window(limits.get("primary_window"))?,
        chat_gpt_window(limits.get("secondary_window"))?,
    ];
    Ok(slots.into_iter().flatten().collect())
}

/// One of Kimi Code's quotas: `limit` and `used` (or `remaining`), as numbers or strings, and its reset.
fn kimi_window(raw: Option<&Value>, minutes: f64) -> Result<Option<UsageWindow>, Unrecognized> {
    let Some(detail) = fields(raw) else {
        return Ok(None);
    };
    let limit = number_of(detail.get("limit"));
    let left = || Some(limit? - number_of(detail.get("remaining"))?);
    let used = number_of(detail.get("used")).or_else(left);
    let (Some(limit), Some(used)) = (limit.filter(|limit| *limit > 0.0), used) else {
        return Ok(None);
    };
    let reset = said(detail.get("resetTime")).or(detail.get("resetAt"));
    Ok(Some(UsageWindow {
        minutes: Some(minutes),
        resets_at: iso_time(reset)?,
        ..UsageWindow::new(window_kind(Some(minutes)), percent((used / limit) * 100.0))
    }))
}

/// How many minutes a unit of Kimi Code's is.
fn kimi_unit(window: Option<&Value>) -> f64 {
    let unit = window.and_then(|window| window.get("timeUnit"));
    let unit = unit
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_uppercase();
    match unit.as_str() {
        unit if SECONDS.test(unit) => 1.0 / 60.0,
        unit if MINUTES.test(unit) => 1.0,
        unit if HOURS.test(unit) => 60.0,
        unit if DAYS.test(unit) => 24.0 * 60.0,
        _ => 1.0,
    }
}

/// The windows in Kimi Code's usage answer (`/coding/v1/usages`): `usage` is the week, and `limits` the shorter windows,
/// each with its length.
pub fn kimi_usage_windows(answer: &Value) -> Windows {
    let body = fields(Some(answer)).ok_or(Unrecognized("no usage"))?;
    let mut windows = Vec::new();
    windows.extend(kimi_window(body.get("usage"), 7.0 * 24.0 * 60.0)?);
    let limits = body.get("limits").and_then(Value::as_array);
    for limit in limits.into_iter().flatten() {
        let window = limit.get("window").filter(|window| window.is_object());
        let duration = number_of(window.and_then(|window| window.get("duration")));
        let minutes = duration.map_or(5.0 * 60.0, |duration| duration * kimi_unit(window));
        // `Math.round`: a half goes up, below nothing too.
        windows.extend(kimi_window(limit.get("detail"), (minutes + 0.5).floor())?);
    }
    if windows.is_empty() {
        return Err(Unrecognized("no quota"));
    }
    Ok(windows)
}

/// The windows in Grok's billing answer (`/v1/billing?format=credits`, its own fields or under `config`): the week's
/// credits used, in percent, and the month's spend against its limit where it has one, each until its period ends. A
/// week the answer confirms with no share given is unused.
pub fn grok_usage_windows(answer: &Value) -> Windows {
    /// A sum of money as Grok gives it: `{ val }`, a number or a string.
    fn money(value: Option<&Value>) -> Option<f64> {
        number_of(fields(value)?.get("val"))
    }
    let body = fields(Some(answer)).ok_or(Unrecognized("no billing"))?;
    let config = fields(body.get("config")).unwrap_or(body);
    let period = fields(config.get("currentPeriod"));
    let ends = said(period.and_then(|period| period.get("end")));
    let resets_at = iso_time(ends.or(config.get("billingPeriodEnd")))?;
    let until = |kind, used| UsageWindow {
        resets_at: resets_at.clone(),
        ..UsageWindow::new(kind, percent(used))
    };
    let limit = money(config.get("monthlyLimit")).filter(|limit| *limit > 0.0);
    let monthly = limit.zip(money(config.get("used")));
    let named = period.and_then(|period| period.get("type"));
    let week = named.and_then(Value::as_str) == Some("USAGE_PERIOD_TYPE_WEEKLY");
    let unused = (week && monthly.is_none()).then_some(0.0);
    let mut windows = Vec::new();
    if let Some(weekly) = number_of(config.get("creditUsagePercent")).or(unused) {
        windows.push(until(WindowKind::Weekly, weekly));
    }
    if let Some((limit, used)) = monthly {
        windows.push(until(WindowKind::Monthly, (used / limit) * 100.0));
    }
    if windows.is_empty() {
        return Err(Unrecognized("no credits or monthly spend"));
    }
    Ok(windows)
}
