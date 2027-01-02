//! Claude Code: the Agent SDK's `rate_limit_event`, which claude-agent-acp puts in a `usage_update`'s
//! `_meta["_claude/rateLimit"]`.

use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::Value;

use super::{UsageWindow, WindowKind};
use crate::dates;
use crate::json::{Fields, entries, fields};

/// A window by the event's name for it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    kind: WindowKind,
    label: Option<String>,
    model: Option<String>,
    spend: Option<bool>,
}

/// Every window Althar knows, as `packages/provider-adapters/tests/vectors/eventVectors.test.ts` writes them.
static WINDOWS: LazyLock<Vec<(String, Named)>> = LazyLock::new(|| {
    let read: Fields = serde_json::from_str(include_str!("claudeWindows.json")).unwrap_or_default();
    read.into_iter()
        .filter_map(|(name, said)| Some((name, serde_json::from_value(said).ok()?)))
        .collect()
});

/// One of Claude's windows as an event gives it: its use a fraction of 1, its reset in epoch seconds; none where it isn't
/// one Althar knows, or its reset is no time.
fn window(event: &Fields, name: &str) -> Option<UsageWindow> {
    let (_, named) = WINDOWS.iter().find(|(own, _)| own == name)?;
    let used = event.get("utilization")?.as_f64()?;
    let resets_at = match event.get("resetsAt") {
        None | Some(Value::Null) => None,
        Some(seconds) => Some(dates::iso((seconds.as_f64()? * 1000.0) as i64)?),
    };
    Some(UsageWindow {
        kind: named.kind,
        label: named.label.clone(),
        minutes: None,
        used_percent: ((used * 1000.0 + 0.5).floor() / 10.0).clamp(0.0, 100.0),
        resets_at,
        model: named.model.clone(),
        spend: named.spend,
        soft: None,
    })
}

/// The windows one `rate_limit_event` describes. Its own `rateLimitType` names the window nearest its limit, with a
/// `utilization` only once that is past a warning threshold. The CLI also sends each window it tracks in `unifiedWindows`,
/// whenever one's rounded percentage, reset or status moves: those are the windows, and the event's own adds one they
/// don't carry, such as a model's week.
pub fn claude_rate_limit_windows(info: Option<&Value>) -> Vec<UsageWindow> {
    let Some(event) = fields(info) else {
        return Vec::new();
    };
    let tracked = fields(event.get("unifiedWindows")).map(entries);
    let mut windows: Vec<UsageWindow> = tracked
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, said)| window(said.as_object()?, name))
        .collect();
    let own = event.get("rateLimitType").and_then(Value::as_str);
    if let Some(own) = own.and_then(|name| window(event, name))
        && !windows
            .iter()
            .any(|one| one.kind == own.kind && one.label == own.label)
    {
        windows.push(own);
    }
    windows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_window_is_read() {
        let written: Fields =
            serde_json::from_str(include_str!("claudeWindows.json")).expect("JSON");
        assert_eq!(WINDOWS.len(), written.len());
        assert!(!written.is_empty());
    }
}
