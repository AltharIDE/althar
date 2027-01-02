//! Who leads, as it is chosen and kept: an agent, its model and how hard it thinks.

use althar_record::fields;
use althar_record::json::Json;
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

impl LeadChoice {
    /// As a session keeps who leads next: what it doesn't say is left out.
    pub fn next_said(&self) -> Json {
        fields! {
            "agentId" => self.agent_id.clone(),
            "model" if self.model.clone(),
            "effort" if self.effort.clone(),
        }
    }

    /// As a session keeps what was chosen.
    pub fn choice_said(&self) -> Json {
        fields! {
            "agentId" => self.agent_id.clone(),
            "model" => self.model.clone(),
            "effort" => self.effort.clone(),
        }
    }
}
