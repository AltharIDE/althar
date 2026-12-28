//! How much of an account's plan is used (`provider-adapters/src/usage`, docs/plans/plan-usage.md). A plan has windows
//! (five hours, a week, a month) that each fill up and reset. Where the numbers come from differs by agent: what Claude
//! Code says of it as it works, an agent's own channel (`read_agent_usage`), OpenCode's command, or the provider's usage
//! address read with the account's own sign-in (`UsageReader`). Everything above reads `AccountUsage` only.

mod agents;
mod channel;
mod claude;
mod credentials;
mod opencode;
mod pairs;
mod providers;
mod reader;
pub mod said;
mod string_finder;
mod windows;

use serde::{Deserialize, Serialize};

pub use agents::{codex_usage, copilot_usage};
pub use channel::{Asking, read_agent_usage};
pub use claude::claude_rate_limit_windows;
pub use opencode::{
    CredentialResolution, CredentialsRead, OPENCODE_GO, OpenCodeCredential, go_readable,
    opencode_cannot_list, opencode_credentials, opencode_go_usage, read_opencode_credentials,
    read_opencode_go_usage, resolve_opencode_credential,
};
pub use pairs::{
    Classification, EndpointSource, UsagePair, UsageSourceSpec, no_reading_of, plan_pair_of,
    usage_pairs,
};
pub(crate) use providers::capitalized;
pub use providers::{
    chat_gpt_usage_windows, claude_usage_windows, grok_usage_windows, kimi_usage_windows,
};
pub use reader::{EndpointRead, UsageAccount, UsageFault, UsageReader, Waiting};
pub use said::{UsageFailure, usage_failure_of};
pub use windows::{Unrecognized, left_of, stops_work, tightest_window, window_kind};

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

impl UsageWindow {
    /// A window with nothing said of it but its kind and its use.
    pub fn new(kind: WindowKind, used_percent: f64) -> Self {
        Self {
            kind,
            label: None,
            minutes: None,
            used_percent,
            resets_at: None,
            model: None,
            spend: None,
            soft: None,
        }
    }
}

/// Where an account's numbers came from, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageSource {
    /// ACP itself.
    Acp,
    /// An adapter's extension of it.
    AcpExtension,
    /// The agent's own channel.
    Agent,
    /// The provider's usage address.
    Endpoint,
}

/// How much of an account's plan is used.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountUsage {
    /// Its windows.
    pub windows: Vec<UsageWindow>,
    /// Where they came from.
    pub source: UsageSource,
    /// When Althar saw these numbers, ISO 8601 in UTC.
    pub observed_at: String,
    /// The plan, as the agent names it: `plus`, `pro`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
}

/// What an agent's own channel, or its command, said of a plan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UsageRead {
    /// Its windows.
    Usage {
        /// The account's usage.
        usage: AccountUsage,
    },
    /// It answered, with no plan window: an API key, or a plan it gives none for.
    None,
    /// It couldn't be asked, or its answer wasn't one Althar knows.
    Failed {
        /// Why, in its own words, for the log; `usage_failure_of` words it for the person.
        message: String,
    },
}

impl UsageRead {
    fn failed(message: impl Into<String>) -> Self {
        Self::Failed {
            message: message.into(),
        }
    }
}
