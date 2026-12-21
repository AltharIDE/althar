//! How every screen names who works (ADR-015; the renderer's `shared/models/modelNames.ts`): the model, as people know
//! it, with its maker's mark, and on hover the agent that runs it and, where known, the account. An agent's own default is
//! named as the model it stands for; until the agent has said what it offers, the agent's name. How hard it thinks is
//! named as the model picker names it.
//!
//! The renderer's three hooks (`useModelNames`, `useEffortNames`, `useStepEfforts`) and `useProviderNames` each read the
//! window's models (`data::models`) and the agents' status, and name from them: here one [`ModelNames`] is made of what
//! they read, and a screen makes another as they change.

use althar_contract::{AgentModels, AgentStatus};
use althar_words::words;

use super::catalog::{
    Catalog, Keeping, ModelInfo, catalog_of, effort_name, info_of, name_of, start_effort_of, via_of,
};

/// A step's efforts by name: the one set for it, and the one it runs at with none set; each none where that can't be
/// known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepEfforts {
    pub effort: Option<String>,
    pub default_effort: Option<String>,
}

/// The naming of models and efforts from every agent's models, switched off or not: a session already on one is still
/// named; by the model alone, the way is on hover.
pub struct ModelNames {
    catalog: Catalog,
    known: Vec<AgentModels>,
}

impl ModelNames {
    /// What the window's models and the agents' status say, each none until read.
    pub fn new(known: Option<&[AgentModels]>, agents: Option<&[AgentStatus]>) -> ModelNames {
        let known = known.unwrap_or_default().to_vec();
        ModelNames {
            catalog: catalog_of(
                &known,
                agents.unwrap_or_default(),
                Keeping {
                    with_blocked: true,
                    with_off: true,
                    apart: false,
                },
            ),
            known,
        }
    }

    /// An effort's name, as the picker shows it, from its agent, its model there and its id; none where it has none, or
    /// isn't known yet.
    pub fn effort(
        &self,
        agent_id: Option<&str>,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> Option<String> {
        let (agent_id, effort) = (agent_id?, effort?);
        effort_name(
            &self.catalog,
            &info_of(&self.catalog, agent_id, model).id,
            Some(effort),
        )
    }

    /// A plan step's efforts by name: the one set for it, and the one it runs at with none set. `elsewhere` is a step that
    /// runs on a worker: a worker says which models it has, never how hard they think or start, so no default of it is
    /// known.
    pub fn step_efforts(
        &self,
        agent_id: &str,
        model: Option<&str>,
        effort: Option<&str>,
        elsewhere: bool,
    ) -> StepEfforts {
        let info = info_of(&self.catalog, agent_id, model);
        StepEfforts {
            effort: effort_name(&self.catalog, &info.id, effort),
            default_effort: if elsewhere {
                None
            } else {
                start_effort_of(&self.catalog, &info)
            },
        }
    }

    /// A model's name from its agent and its id there; none for the agent's own. No agent: nobody yet.
    pub fn model(
        &self,
        agent_id: Option<&str>,
        model: Option<&str>,
        account: Option<&str>,
    ) -> ModelInfo {
        let Some(agent_id) = agent_id else {
            return ModelInfo {
                id: "agent".into(),
                runtime: "agent".into(),
                ..ModelInfo::default()
            };
        };
        let info = info_of(&self.catalog, agent_id, model);
        let Some(account) = account else {
            return info;
        };
        // Keep the way it goes (OpenCode Go) under the account the line names.
        let agent_name = self
            .catalog
            .runtimes
            .iter()
            .find(|runtime| runtime.id == agent_id)
            .map_or(agent_id, |runtime| runtime.name.as_str());
        let via = match &info.via {
            None => via_of(agent_name, Some(account)),
            Some(via) => words().app.conversation.models.with_account(via, account),
        };
        ModelInfo {
            via: Some(via),
            ..info
        }
    }

    /// The provider within an agent that a model goes through, as the agent names it (`OpenCode Go`); its id where the
    /// agent doesn't list the model.
    pub fn provider(&self, agent_id: Option<&str>, model: Option<&str>, provider: &str) -> String {
        self.known
            .iter()
            .find(|each| Some(each.agent_id.as_str()) == agent_id)
            .and_then(|agent| {
                agent
                    .models
                    .iter()
                    .find(|each| Some(each.id.as_str()) == model)
            })
            .and_then(|offered| name_of("", offered).provider)
            .unwrap_or_else(|| provider.to_owned())
    }
}
