//! Who leads, as it is chosen and kept: an agent, its model and how hard it thinks.

use serde::Deserialize;

/// A choice of lead: its model, and how hard it thinks, where it says them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadChoice {
    pub agent_id: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
}
