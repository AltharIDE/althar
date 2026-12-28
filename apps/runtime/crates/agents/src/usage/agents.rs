//! What an agent's own channel for plan usage answers: Codex's `account/rateLimits/read` and Copilot's
//! `account.getQuota`.

use serde_json::Value;

use super::windows::{NO_USE, Unrecognized, iso_seconds, said, window_kind};
use super::{AccountUsage, UsageRead, UsageSource, UsageWindow, WindowKind};
use crate::dates;
use crate::json::{Fields, entries, fields};

/// How far ahead of its reading Copilot's reset date must be to be one, in milliseconds.
const COPILOT_RESET_AHEAD: i64 = 60 * 60_000;

/// An answer that is no usage, said as the person's log has it.
fn odd(agent: &str, why: Unrecognized) -> UsageRead {
    UsageRead::Failed {
        message: format!("{agent} answered with something Althar does not know ({why})."),
    }
}

fn read_at(windows: Vec<UsageWindow>, now: i64, plan: Option<String>) -> UsageRead {
    UsageRead::Usage {
        usage: AccountUsage {
            windows,
            source: UsageSource::Agent,
            observed_at: dates::iso(now).unwrap_or_default(),
            plan,
        },
    }
}

fn codex_window(
    raw: Option<&Value>,
    label: Option<&str>,
) -> Result<Option<UsageWindow>, Unrecognized> {
    let Some(raw) = said(raw) else {
        return Ok(None);
    };
    let field = |name: &str| raw.as_object().and_then(|window| window.get(name));
    let used_percent = field("usedPercent").and_then(Value::as_f64).ok_or(NO_USE)?;
    let minutes = field("windowDurationMins").and_then(Value::as_f64);
    Ok(Some(UsageWindow {
        label: label.map(str::to_owned),
        minutes,
        resets_at: iso_seconds(field("resetsAt"))?,
        // A bucket other than the ordinary one is a model's, named by its limit: it limits that model alone.
        model: label.map(str::to_lowercase),
        ..UsageWindow::new(window_kind(minutes), used_percent)
    }))
}

/// The windows in a Codex rate-limit snapshot. `primary` and `secondary` are slots, not durations: a weekly window can
/// arrive as primary, so each is classified by its length. A spend limit (`individualLimit`, a team plan's cap) has no
/// stated length and is `Other`.
fn codex_snapshot(snapshot: &Fields, extra: bool) -> Result<Vec<UsageWindow>, Unrecognized> {
    let text = |name: &str| snapshot.get(name).and_then(Value::as_str);
    // The ordinary limit has no label; another bucket (a model's) is named by it.
    let label = text("limitName").or(text("limitId")).filter(|_| extra);
    let slots = [
        codex_window(snapshot.get("primary"), label)?,
        codex_window(snapshot.get("secondary"), label)?,
    ];
    let mut windows: Vec<UsageWindow> = slots.into_iter().flatten().collect();
    if let Some(spend) = said(snapshot.get("individualLimit")) {
        let Some(spend) = fields(Some(spend)) else {
            return Err(Unrecognized("a spend limit that is no object"));
        };
        let left = spend.get("remainingPercent").and_then(Value::as_f64);
        let left = left.ok_or(Unrecognized("a spend limit without a remaining share"))?;
        windows.push(UsageWindow {
            label: Some("Spend limit".to_owned()),
            resets_at: iso_seconds(spend.get("resetsAt"))?,
            ..UsageWindow::new(WindowKind::Other, 100.0 - left)
        });
    }
    Ok(windows)
}

fn codex_windows(answer: &Value) -> Result<(Vec<UsageWindow>, Option<String>), Unrecognized> {
    let main = fields(answer.get("rateLimits")).ok_or(Unrecognized("no rate limits"))?;
    let buckets = match said(answer.get("rateLimitsByLimitId")) {
        None => Vec::new(),
        Some(raw) => {
            let raw = fields(Some(raw));
            entries(raw.ok_or(Unrecognized("buckets that are no object"))?)
        }
    };
    let mut windows = Vec::new();
    // The several buckets where there are any ("codex" is the ordinary one); else the single historical one.
    for (id, bucket) in &buckets {
        let snapshot = fields(Some(bucket)).ok_or(Unrecognized("a bucket that is no object"))?;
        windows.extend(codex_snapshot(snapshot, *id != "codex")?);
    }
    if buckets.is_empty() {
        windows = codex_snapshot(main, false)?;
    }
    let plan = main.get("planType").and_then(Value::as_str);
    Ok((windows, plan.map(str::to_owned)))
}

/// What `account/rateLimits/read` answered, as the account's usage. No window is `None` (a key, or a plan Codex gives no
/// limits for); an answer that is not the documented shape, or has a window that does not read, is a fault that says so,
/// so a change on Codex's side shows rather than looking like a plan with no limits.
pub fn codex_usage(answer: &Value, now: i64) -> UsageRead {
    match codex_windows(answer) {
        Ok((windows, _)) if windows.is_empty() => UsageRead::None,
        Ok((windows, plan)) => read_at(windows, now, plan),
        Err(why) => odd("Codex", why),
    }
}

/// Copilot's premium requests, as the month they reset after: none where the plan has no limit on them.
fn copilot_window(answer: &Value, now: i64) -> Result<Option<UsageWindow>, Unrecognized> {
    let snapshots = fields(answer.get("quotaSnapshots"));
    let snapshots = snapshots.ok_or(Unrecognized("no quota snapshots"))?;
    let Some(raw) = said(snapshots.get("premium_interactions")) else {
        return Ok(None);
    };
    let quota = fields(Some(raw)).ok_or(Unrecognized("a quota that is no object"))?;
    let number = |name: &str| quota.get(name).and_then(Value::as_f64);
    let given = number("entitlementRequests");
    let unlimited = quota.get("isUnlimitedEntitlement") == Some(&Value::Bool(true));
    if unlimited || given.is_some_and(|given| given < 0.0) {
        return Ok(None);
    }
    let share = match (given, number("usedRequests")) {
        (Some(given), Some(made)) if given > 0.0 => (made / given) * 100.0,
        _ => {
            let left = number("remainingPercentage");
            100.0 - left.ok_or(Unrecognized("a quota without a use"))?
        }
    };
    let mut resets_at = None;
    if let Some(reset) = said(quota.get("resetDate")) {
        let at = reset.as_str().and_then(dates::date_parse);
        let at = at.ok_or(Unrecognized("a reset date that is no date"))?;
        // Copilot's server gives when it fetched the quota here, not when it resets (github/copilot-sdk#2619), or 1970:
        // kept, the month would count as reset the moment it was read. Only a date still well ahead is a reset.
        if at > now + COPILOT_RESET_AHEAD {
            resets_at = dates::iso(at);
        }
    }
    Ok(Some(UsageWindow {
        resets_at,
        soft: Some(true),
        ..UsageWindow::new(WindowKind::Monthly, share.clamp(0.0, 100.0))
    }))
}

/// What `account.getQuota` answered, as the account's usage: its premium requests, which a Copilot CLI turn draws on. The
/// share used is from the requests made of those the plan gives, or else from the share left. A plan with no limit on
/// them, or none given, is `None`. An answer that isn't the shape its SDK's types give is a fault that says so. Copilot
/// works on past them, so the month is shown and never steers work (`soft`).
pub fn copilot_usage(answer: &Value, now: i64) -> UsageRead {
    match copilot_window(answer, now) {
        Ok(None) => UsageRead::None,
        Ok(Some(window)) => read_at(vec![window], now, None),
        Err(why) => odd("Copilot", why),
    }
}
