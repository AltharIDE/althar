//! Who runs a conversation (the renderer's `shared/models/models.ts`, its choices): an agent, its model, how hard it thinks, and what
//! a thread's session says of them. The catalogue of models the pickers list is ported with the pickers.

use althar_contract::SessionSummary;

/// Who runs a conversation: an agent, its model, how hard it thinks. None is the agent's own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Choice {
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Choice {
    pub fn new(agent_id: &str, model: Option<&str>, effort: Option<&str>) -> Choice {
        Choice {
            agent_id: agent_id.to_owned(),
            model: model.map(str::to_owned),
            effort: effort.map(str::to_owned),
        }
    }

    /// The same model, thinking as hard as `effort` says.
    pub fn with_effort(&self, effort: Option<&str>) -> Choice {
        Choice {
            effort: effort.map(str::to_owned),
            ..self.clone()
        }
    }

    /// The same model and effort, on another agent.
    pub fn on_agent(&self, agent_id: &str) -> Choice {
        Choice {
            agent_id: agent_id.to_owned(),
            ..self.clone()
        }
    }
}

/// A model's id in the kit's lists: its agent's id, then its own; an agent's own default has none.
pub fn key_of(agent_id: &str, model: Option<&str>) -> String {
    format!("{agent_id}:{}", model.unwrap_or(""))
}

/// The agent and model a key names. Agent ids have no colon; a model's may.
pub fn choice_of(key: &str) -> (String, Option<String>) {
    match key.split_once(':') {
        Some((agent, "")) => (agent.to_owned(), None),
        Some((agent, model)) => (agent.to_owned(), Some(model.to_owned())),
        None => (
            String::new(),
            Some(key.to_owned()).filter(|key| !key.is_empty()),
        ),
    }
}

/// The choice a running thread is on.
pub fn running_on(session: &SessionSummary) -> Choice {
    Choice {
        agent_id: session.agent_id.clone(),
        model: session.model.clone(),
        effort: session.effort.clone(),
    }
}

/// Who a held session leads as from its next turn, where its lead was changed and the agent isn't set to it yet: a model
/// or effort the person just picked, or another agent a tool chose. None where nothing waits.
pub fn upcoming_on(session: &SessionSummary) -> Option<Choice> {
    let next = session.next_lead.as_ref()?;
    let same = next.agent_id == session.agent_id;
    Some(Choice {
        agent_id: next.agent_id.clone(),
        model: next
            .model
            .clone()
            .or_else(|| same.then(|| session.model.clone()).flatten()),
        effort: next
            .effort
            .clone()
            .or_else(|| same.then(|| session.effort.clone()).flatten()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_model_by_its_agent_and_its_own_id() {
        assert_eq!(key_of("claude-code", Some("opus")), "claude-code:opus");
        assert_eq!(key_of("codex", None), "codex:");
        assert_eq!(choice_of("codex:"), ("codex".to_owned(), None));
        assert_eq!(
            choice_of("opencode:opencode-go/x:y"),
            ("opencode".to_owned(), Some("opencode-go/x:y".to_owned()))
        );
    }
}
