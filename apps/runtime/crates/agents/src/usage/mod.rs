//! How much of a plan is used (`provider-adapters/src/usage`): here, what Claude Code says of it as it works.
//!
//! What asks an agent or its provider (`usage.ts`'s channels, `usageSources.ts`) is still the TypeScript's.

mod claude;

use serde::{Deserialize, Serialize};

pub use claude::claude_rate_limit_windows;

/// The windows plans have, told apart by their length; anything else is `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowKind {
    /// Five hours.
    FiveHour,
    /// A week.
    Weekly,
    /// A month.
    Monthly,
    /// Any other.
    Other,
}

/// One window of a plan's use.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    /// How long it is.
    pub kind: WindowKind,
    /// The agent's own name for it, where it gave one: a model's limit, or a spend limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How long the window is, in minutes, when the source said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
    /// How much of it is used, 0 to 100.
    pub used_percent: f64,
    /// When it resets, ISO 8601 in UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
    /// The models it limits, by a word of their ids or names; none where it limits every model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Money spent past the plan, not room in it: never a plan's tightest limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend: Option<bool>,
    /// Shown, but work goes on past it: never a plan's tightest limit either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soft: Option<bool>,
}
