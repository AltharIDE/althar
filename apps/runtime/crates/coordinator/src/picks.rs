//! A step's model, as list_models names it; or, as plans once did, an agent and its own id for the model. And how hard it
//! thinks, where named (packages/runtime/src/workflow/plans/stepPick.ts). Every tool that names an agent or a model
//! resolves it here, so each takes a name as list_models writes it or the agent's own id, and refuses one that doesn't
//! resolve at the call, with what the agent offers.

use althar_kit::js;
use althar_record::Lane;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::agents::accounts::limits::Limits;
use althar_rt_place::agents::accounts::usage::PlanUsage;
use althar_rt_place::agents::models::names::{Named, is_agent_default, known_model_name};
use althar_rt_place::agents::models::offered::{Effort, OfferedModel};
use althar_rt_place::agents::models::preferences::{blocked_models, is_agent_off};
use althar_rt_place::agents::models::usable::{
    COORDINATORS_USE, Route, UsableModel, describe_models, route_to, usable_models,
};
use althar_rt_store::Reads;
use althar_rt_store::drafts::WrittenPick;
use althar_rules::json::Json as Input;
use althar_tools::failure::{Failure, Says};

/// Who a step is, as an agent names them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    pub model: Option<String>,
    pub agent: Option<String>,
    pub effort: Option<String>,
}

impl Pick {
    /// As a tool was given it.
    pub fn of(given: &Input) -> Self {
        let text = |name| given.field(name).and_then(Input::text).map(str::to_owned);
        Self {
            model: text("model"),
            agent: text("agent"),
            effort: text("effort"),
        }
    }
}

impl From<WrittenPick> for Pick {
    fn from(written: WrittenPick) -> Self {
        Self {
            model: written.model,
            agent: written.agent,
            effort: written.effort.flatten(),
        }
    }
}

/// A step's agent, on a model of its own or on its default, at an effort where one is named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Step {
    /// As a plan keeps it.
    pub fn planned(&self, key: &str) -> Json {
        fields! {
            "key" => key,
            "agentId" => self.agent_id.as_str(),
            "model" => self.model.clone(),
            "effort" if self.effort.clone(),
            "skipped" => false,
        }
    }
}

/// How a step is asked for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Asked<'a> {
    /// What the model is named for, where it isn't a plan of the coordinator's.
    pub used: Option<&'a str>,
    /// The agent is the one asked for, never another that offers the same model.
    pub keep_agent: bool,
}

/// What resolves who a step is.
#[derive(Clone)]
pub struct Picks {
    pub limits: Limits,
    pub plan_usage: PlanUsage,
    pub reads: Reads,
    pub says: Says,
}

/// A step's effort, where the plan names one: one of the levels its model takes the way it goes, by its id or its name, kept
/// as its id. Any other is refused, with the ones it takes. Left out, the step starts at the person's default for the
/// model, or else at the model's own.
fn effort_of(
    named: &str,
    levels: &[Effort],
    asked: Option<&str>,
) -> Result<Option<String>, Failure> {
    let Some(asked) = asked else {
        return Ok(None);
    };
    let wanted = js::trim(asked).to_lowercase();
    let is_it =
        |one: &&Effort| one.id.to_lowercase() == wanted || one.name.to_lowercase() == wanted;
    if let Some(level) = levels.iter().find(is_it) {
        return Ok(Some(level.id.clone()));
    }
    let ids: Vec<&str> = levels.iter().map(|one| one.id.as_str()).collect();
    Err(Failure::Refused(if levels.is_empty() {
        format!("{named} has no effort to set. Leave effort out.")
    } else {
        format!(
            "{named} has no effort {asked}. Name one of its efforts, as list_models writes them: {}; or leave effort out.",
            ids.join(", ")
        )
    }))
}

/// On the way it goes, at an effort that model takes there; named as the plan names it.
fn on(route: &Route, named: &str, effort: Option<&str>) -> Result<Step, Failure> {
    Ok(Step {
        effort: effort_of(named, &route.efforts, effort)?,
        agent_id: route.agent_id.clone(),
        model: Some(route.model.clone()),
    })
}

impl Picks {
    async fn usable(&self, project_id: &str) -> Result<Vec<UsableModel>, Failure> {
        let usable = usable_models(&self.limits, &self.plan_usage, Some(project_id)).await;
        usable.map_err(|error| self.says.failed(error))
    }

    fn described(&self, usable: &[UsableModel], asked: Asked<'_>) -> String {
        let base = self.limits.base();
        let now = base.background.clock().now_millis();
        let used = asked.used.unwrap_or(COORDINATORS_USE);
        describe_models(usable, now, &base.face(), used)
    }

    /// An agent, by its id or its name ("claude-code", "Claude Code"); its id.
    fn agent_id(&self, asked: &str) -> Result<String, Failure> {
        let wanted = js::trim(asked).to_lowercase();
        let all: Vec<_> = self.limits.base().agents.all().into_iter().collect();
        let found = all
            .iter()
            .find(|agent| agent.id.to_lowercase() == wanted || agent.name.to_lowercase() == wanted);
        if let Some(found) = found {
            return Ok(found.id.clone());
        }
        let names: Vec<String> = (all.iter())
            .map(|agent| format!("{} ({})", agent.name, agent.id))
            .collect();
        Err(Failure::Refused(format!(
            "Althar has no agent {asked}. It has: {}.",
            names.join(", ")
        )))
    }

    /// A step's agent, model and effort, from what the plan names (ADR-015): a model as list_models writes it, taken the
    /// best way there is; or an agent, on its own id for a model or on its own default. An agent may be named by its id or
    /// its name, and its model by its name or its id there.
    pub async fn step_of(
        &self,
        project_id: &str,
        pick: &Pick,
        asked: Asked<'_>,
    ) -> Result<Step, Failure> {
        let effort = pick.effort.as_deref();
        let agent_id = pick.agent.as_deref().map(|agent| self.agent_id(agent));
        let agent_id = agent_id.transpose()?;
        // An agent the person turned off takes no step, on any model: the model named goes another way, where one has it and
        // the agent isn't the one asked for (a step handed on); else it is refused, with what can be used.
        if let Some(agent_id) = &agent_id {
            let id = agent_id.clone();
            let off = self.reads.run(Lane::Background, move |connection| {
                is_agent_off(connection, &id)
            });
            if off.await.map_err(|error| self.says.failed(error))? {
                let usable = self.usable(project_id).await?;
                let model = pick.model.as_deref().filter(|_| !asked.keep_agent);
                let elsewhere =
                    model.and_then(|model| Some((route_to(&usable, model, None)?, model)));
                if let Some((elsewhere, model)) = elsewhere {
                    return on(elsewhere, model, effort);
                }
                return Err(Failure::Refused(format!(
                    "The person turned {} off: no work goes to it. {}",
                    self.name_of(agent_id),
                    self.described(&usable, asked)
                )));
            }
        }
        if let Some(model) = &pick.model {
            let usable = self.usable(project_id).await?;
            let route = route_to(&usable, model, agent_id.as_deref());
            // On the agent named, the model must go that way: another agent's route to it is not the one asked for.
            let goes = |route: &&Route| {
                (agent_id.as_ref()).is_none_or(|agent_id| route.agent_id == *agent_id)
            };
            if let Some(route) = route.filter(goes) {
                return on(route, model, effort);
            }
            if agent_id.is_none() {
                return Err(Failure::Refused(format!(
                    "No model called {model} can be used now. {}",
                    self.described(&usable, asked)
                )));
            }
        }
        let Some(agent_id) = agent_id else {
            return Err(Failure::Refused(match asked.used {
                None => "Name the model, as list_models writes it.".to_owned(),
                Some(used) => format!("Name the model, for {used}."),
            }));
        };
        self.on_agent(project_id, &agent_id, pick, asked).await
    }

    fn name_of(&self, agent_id: &str) -> String {
        let agent = self.limits.base().agents.find(agent_id);
        agent.map_or_else(|| agent_id.to_owned(), |agent| agent.name.clone())
    }

    /// On the agent named, which no usable model goes by the name asked for: its own id for one, or its own default. The
    /// model must be one it has actually offered, even while its catalog is still loading.
    async fn on_agent(
        &self,
        project_id: &str,
        agent_id: &str,
        pick: &Pick,
        asked: Asked<'_>,
    ) -> Result<Step, Failure> {
        let name = self.name_of(agent_id);
        let effort = pick.effort.as_deref();
        let of = |model: &OfferedModel| {
            let agent = Named {
                id: agent_id,
                name: &name,
            };
            known_model_name(agent, model.named())
        };
        let Some(asked_for) = &pick.model else {
            // On its own default, its efforts aren't known, so none is taken.
            return Ok(Step {
                effort: effort_of(&format!("{name}'s default model"), &[], effort)?,
                agent_id: agent_id.to_owned(),
                model: None,
            });
        };
        let catalog = self.limits.catalog().await;
        let catalog = catalog.map_err(|error| self.says.failed(error))?;
        let offered: &[OfferedModel] = (catalog.iter())
            .find(|one| one.agent_id == agent_id)
            .map_or(&[], |one| &one.models);
        let id = agent_id.to_owned();
        let blocked = self.reads.run(Lane::Background, move |connection| {
            blocked_models(connection, &id)
        });
        let blocked = blocked.await.map_err(|error| self.says.failed(error))?;
        let switched_off = |model: &str, usable: &[UsableModel]| {
            let whose = match asked.keep_agent {
                true => format!(" for {name}"),
                false => String::new(),
            };
            Failure::Refused(format!(
                "The person switched {model} off{whose}. {}",
                self.described(usable, asked)
            ))
        };
        // A model the person switched off is off, whether or not the agent offers it: said so before what it offers.
        if blocked.contains(asked_for) && !offered.iter().any(|one| one.id == *asked_for) {
            return Err(switched_off(asked_for, &self.usable(project_id).await?));
        }
        if offered.is_empty() {
            return Err(Failure::Refused(format!(
                "{name}'s available models aren't known yet. Call list_models again before naming a model, or leave model out to use its own default."
            )));
        }
        let wanted = js::trim(asked_for).to_lowercase();
        let by_id = offered.iter().find(|one| one.id.to_lowercase() == wanted);
        let by_name = || {
            let mut own = (offered.iter()).filter(|one| !is_agent_default(&one.name));
            own.find(|one| of(one).to_lowercase() == wanted)
        };
        let Some(known) = by_id.or_else(by_name) else {
            let names: Vec<String> = (offered.iter())
                .filter(|one| !is_agent_default(&one.name))
                .map(|one| format!("{} ({})", of(one), one.id))
                .collect();
            let offers = match names.is_empty() {
                true => String::new(),
                false => format!(" It offers: {}.", names.join(", ")),
            };
            return Err(Failure::Refused(format!(
                "{name} doesn't offer {asked_for}.{offers} Name one as list_models writes it, or its id."
            )));
        };
        // Named the old way, by agent, a model the person switched off is still off: the same model another way, by the name
        // people know it by, or none. Where the agent is the one asked for, it isn't taken to another.
        if blocked.contains(&known.id) {
            let usable = self.usable(project_id).await?;
            let elsewhere = match asked.keep_agent {
                true => None,
                false => route_to(&usable, &of(known), None),
            };
            return match elsewhere {
                Some(elsewhere) => on(elsewhere, &known.id, effort),
                None => Err(switched_off(&known.id, &usable)),
            };
        }
        Ok(Step {
            effort: effort_of(asked_for, &known.efforts, effort)?,
            agent_id: agent_id.to_owned(),
            model: Some(known.id.clone()),
        })
    }
}
