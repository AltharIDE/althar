//! One ranking for both picking an agent and picking its model, where work goes elsewhere: the strongest free model on a
//! plan. Models from the other step's maker come last, even on another agent. Room comes before strength; within five
//! points of the strongest, a known different maker is preferred, then score and preferences. It never spends on a key
//! unasked.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;

use althar_agents::registry::Agent;
use althar_record::Lane;
use althar_rt_store::ActError;
use althar_rt_store::reads::first;

use super::super::sign_ins::ProviderStands;
use super::ways::{plan_pays, through};
use super::{Limits, Room};
use crate::agents::models::facts::{Facts, ModelFact, fact_for};
use crate::agents::models::maker::{maker_of, model_key};
use crate::agents::models::names::{Named, is_agent_default, tail_of};
use crate::agents::models::offered::{AgentModels, stands_for, takes_work};

/// An agent and a model there; the agent's own default where it names none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice<'a> {
    /// The agent.
    pub agent_id: &'a str,
    /// The model.
    pub model: Option<&'a str>,
}

/// Another agent and model work can go to, on one of its accounts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Takeover {
    /// The agent.
    pub agent_id: String,
    /// The model; none for the agent's own default.
    pub model: Option<String>,
    /// It is the other step's maker's, or its agent's where the makers aren't known.
    pub own_work: bool,
    /// The account.
    pub account_id: String,
    /// It is known to be another model than the one the work was on.
    pub other_model: bool,
}

/// What is asked of the ranking.
#[derive(Clone, Copy, Default)]
pub struct Ranking<'a> {
    /// The project whose rules hold it.
    pub project_id: Option<&'a str>,
    /// What the work's worker can start, where it runs on one.
    pub accepts: Option<&'a (dyn Fn(Choice<'_>) -> bool + Send + Sync)>,
    /// What the work was planned on.
    pub planned: Option<Choice<'a>>,
    /// What it was on.
    pub from: Option<Choice<'a>>,
    /// What the other step runs on.
    pub other: Option<Choice<'a>>,
    /// The agents it doesn't go to.
    pub besides: &'a [String],
    /// The one it may go to.
    pub only: Option<&'a str>,
    /// Never to one nearly out.
    pub with_room: bool,
    /// The work is a review of the other step, which it never goes to.
    pub reviewing: bool,
}

/// A way found, and what it is ranked by.
pub(super) struct Found {
    pub(super) takeover: Takeover,
    pub(super) same_model: bool,
    low: bool,
    same_maker: bool,
    is_other: bool,
    score: f64,
    preferred: bool,
}

/// Which model it is, whichever agent offers it: by the agent's id for it without its provider (`opencode-go/gpt-6.2-sol` is
/// Codex's `gpt-6.2-sol`), by its name as people know it, and by the list's id.
fn model_keys(facts: &Facts, agent: &Agent, model: Named<'_>) -> Vec<String> {
    let of = named(agent);
    let mut keys = vec![
        format!("id:{}", tail_of(model.id).to_lowercase()),
        model_key(None, of, model),
    ];
    keys.extend(fact_for(facts, of, model).map(|fact| fact.slug.clone()));
    keys
}

pub(crate) fn named(agent: &Agent) -> Named<'_> {
    Named {
        id: &agent.id,
        name: &agent.name,
    }
}

fn offered_by<'a>(catalog: &'a [AgentModels], agent_id: &str) -> Option<&'a AgentModels> {
    catalog.iter().find(|one| one.agent_id == agent_id)
}

/// Scores are the same Artificial Analysis indices list_models shows. Coding and agentic weigh equally for a task step;
/// intelligence breaks a tie.
fn score_of(fact: Option<&ModelFact>) -> f64 {
    fact.map_or(-1.0, |fact| {
        let of = |index: Option<f64>| index.or(fact.intelligence).unwrap_or(-1.0);
        f64::midpoint(of(fact.coding), of(fact.agentic)) + fact.intelligence.unwrap_or(0.0) / 1000.0
    })
}

impl Limits {
    /// The keys of the model a choice runs, its agent's named default resolved; none where it isn't known.
    fn choice_keys(
        &self,
        catalog: &[AgentModels],
        facts: &Facts,
        choice: Option<Choice<'_>>,
    ) -> Vec<String> {
        let Some(choice) = choice else {
            return Vec::new();
        };
        let offered = offered_by(catalog, choice.agent_id);
        let models = offered.map_or(&[][..], |one| &one.models);
        // An agent's own default is the model its entry names, where it names one of the agent's.
        let on = choice.model.or_else(|| offered?.model.as_deref());
        let agent = self.0.base.agents.find(choice.agent_id);
        let Some((agent, id)) = agent.zip(stands_for(models, on)) else {
            return Vec::new();
        };
        match models.iter().find(|one| one.id == id) {
            Some(model) if is_agent_default(&model.name) => Vec::new(),
            Some(model) => model_keys(facts, &agent, model.named()),
            None => model_keys(
                facts,
                &agent,
                Named {
                    id,
                    name: tail_of(id),
                },
            ),
        }
    }

    fn maker_for(
        &self,
        catalog: &[AgentModels],
        facts: &Facts,
        choice: Option<Choice<'_>>,
    ) -> Option<String> {
        let choice = choice?;
        let agent = self.0.base.agents.find(choice.agent_id);
        let offered = offered_by(catalog, choice.agent_id);
        let model = offered.and_then(|offered| {
            let on = choice.model.or(offered.model.as_deref());
            offered
                .models
                .iter()
                .find(|one| Some(one.id.as_str()) == on)
        });
        let model = model.map(|model| model.named());
        let fact = agent.as_deref().zip(model);
        let fact = fact.and_then(|(agent, model)| fact_for(facts, named(agent), model));
        maker_of(fact, agent.as_deref(), model)
    }

    /// The model work on the agent would take: the one planned there, else the project's latest session's, while the agent
    /// still offers it; otherwise its own default.
    async fn preferred_model(
        &self,
        catalog: &[AgentModels],
        agent_id: &str,
        project_id: &str,
        planned: Option<Choice<'_>>,
    ) -> Result<Option<String>, ActError> {
        let planned = planned.filter(|planned| planned.agent_id == agent_id);
        if let Some(model) = planned.and_then(|planned| planned.model) {
            return Ok(Some(model.to_owned()));
        }
        let of = [project_id.to_owned(), agent_id.to_owned()];
        let last = self.0.base.reads.run(Lane::Interactive, move |connection| {
            first(
                connection,
                "SELECT model FROM provider_sessions WHERE project_id = ?1 AND agent_id = ?2 AND model IS NOT NULL
                   AND config IS NOT NULL AND state <> 'failed'
                 ORDER BY started_at DESC, rowid DESC LIMIT 1",
                of,
                |row| row.get::<_, String>(0),
            )
        });
        let last = last.await?;
        // History includes automatic picks too.
        let offered = offered_by(catalog, agent_id);
        Ok(last.filter(|last| {
            let models = offered.map_or(&[][..], |one| &one.models);
            let there = |one: &crate::agents::models::offered::OfferedModel| {
                one.id == *last && !is_agent_default(&one.name)
            };
            models.iter().any(there) && takes_work(offered, Some(last))
        }))
    }

    /// Every way there is, the best first.
    pub(super) async fn ranked(&self, input: Ranking<'_>) -> Result<Vec<Found>, ActError> {
        let parts = &self.0.parts;
        let catalog = parts.models.catalog().await?;
        let facts = parts.facts.all();
        let rules = self.rules(input.project_id).await?;
        let from = input.from.or(input.planned);
        let other_maker = self.maker_for(&catalog, &facts, input.other);
        let from_maker = self.maker_for(&catalog, &facts, from);
        // The model the other step runs, its agent's named default resolved: the one that is the other step itself.
        let other_id = input.other.and_then(|other| {
            let offered = offered_by(&catalog, other.agent_id);
            let models = offered.map_or(&[][..], |one| &one.models);
            stands_for(models, other.model.or_else(|| offered?.model.as_deref()))
        });
        let from_keys = self.choice_keys(&catalog, &facts, from);
        let mut found = Vec::new();
        for agent in self.0.base.agents.all() {
            let offered = offered_by(&catalog, &agent.id);
            let passed = input.besides.contains(&agent.id)
                || input.only.is_some_and(|only| only != agent.id)
                // Turned off as a whole, it takes no work, on any model: not even as the last way there is.
                || offered.is_some_and(|one| one.off);
            if passed || !self.is_installed(&agent).await {
                continue;
            }
            let preferred = match input.project_id {
                None => None,
                Some(project) => {
                    self.preferred_model(&catalog, &agent.id, project, input.planned)
                        .await?
                }
            };
            let ways = self.runnable(&agent.id, &rules).await?;
            // How each account's providers stand, asked once for all its models.
            let mut providers: HashMap<&str, Vec<ProviderStands>> = HashMap::new();
            for model in candidates(offered, preferred.as_deref()) {
                let choice = Choice {
                    agent_id: &agent.id,
                    model: model.map(|model| model.id),
                };
                if input.accepts.is_some_and(|accepts| !accepts(choice)) {
                    continue;
                }
                let fact = model.and_then(|model| fact_for(&facts, named(&agent), model));
                let maker = maker_of(fact, Some(&agent), model);
                let own_work = input
                    .other
                    .is_some_and(|other| match (&other_maker, &maker) {
                        (Some(other), Some(maker)) => other == maker,
                        _ => agent.id == other.agent_id,
                    });
                // Only an account that may offer the model: one known not to would fail its turn.
                let lacking = self.lacking(&agent.id, choice.model);
                // A model the agent picks itself goes through the provider of its default.
                let runs = choice.model.or_else(|| offered?.model.as_deref());
                let through = runs.and_then(|model| through(&agent, model));
                let named = model.map(|model| format!("{} {}", model.id, model.name));
                let mut to: Option<(&str, bool)> = None;
                for way in self.ordered(&ways, rules.strategy, choice.model) {
                    let id = way.account.id.as_str();
                    if way.marks.out.is_some() || lacking.iter().any(|one| one == id) {
                        continue;
                    }
                    if through.is_some() && !providers.contains_key(id) {
                        providers.insert(id, self.providers(&way.account, &way.check).await);
                    }
                    let stands = providers.get(id).map_or(&[][..], Vec::as_slice);
                    let refused = |one: &ProviderStands| {
                        Some(one.id.as_str()) == through && one.refused_at.is_some()
                    };
                    if stands.iter().any(refused) || !plan_pays(&agent, &way.check, through, stands)
                    {
                        continue;
                    }
                    let room = way.marks.room(named.as_deref(), self.now());
                    if room.as_ref().is_some_and(|room| room.left_percent <= 0.0) {
                        continue;
                    }
                    let low = room.as_ref().is_some_and(Room::low);
                    if to.is_none_or(|(_, was_low)| was_low && !low) {
                        to = Some((id, low));
                    }
                }
                let Some((account_id, low)) = to.filter(|(_, low)| !(input.with_room && *low))
                else {
                    continue;
                };
                let same_model = model.is_some_and(|model| {
                    let keys = model_keys(&facts, &agent, model);
                    keys.iter().any(|key| from_keys.contains(key))
                });
                // The other step itself, on its agent and model: a review by the lead, or a lead by its reviewer, checks
                // nothing.
                let is_other = input.other.is_some_and(|other| {
                    let same = choice.model == other_id || choice.model == other.model;
                    agent.id == other.agent_id
                        && (other_id.is_none() || choice.model.is_none() || same)
                });
                if is_other && input.reviewing {
                    continue;
                }
                let on = offered.map(|one| one.model.as_deref());
                found.push(Found {
                    takeover: Takeover {
                        agent_id: agent.id.clone(),
                        model: choice.model.map(str::to_owned),
                        own_work,
                        account_id: account_id.to_owned(),
                        // Said to be another model only where it is known: an agent's own default may be the same one.
                        other_model: !from_keys.is_empty() && !same_model && model.is_some(),
                    },
                    same_model,
                    low,
                    same_maker: from_maker.is_some() && (maker.is_none() || maker == from_maker),
                    is_other,
                    score: score_of(fact),
                    preferred: choice.model == preferred.as_deref()
                        || (preferred.is_none() && on == Some(choice.model)),
                });
            }
        }
        Ok(best_first(found))
    }

    /// The strongest free way there is, besides the agents given.
    pub async fn free(&self, input: Ranking<'_>) -> Result<Option<Takeover>, ActError> {
        let first = self.ranked(input).await?.into_iter().next();
        Ok(first.map(|first| first.takeover))
    }

    /// The strongest free model on one agent (`only`). Same-agent account rotation keeps the plan's selected model.
    pub async fn model_for(&self, input: Ranking<'_>) -> Result<Option<String>, ActError> {
        let agent_id = input.only.unwrap_or_default();
        let planned = input.planned.filter(|planned| planned.agent_id == agent_id);
        if let Some(model) = planned.and_then(|planned| planned.model) {
            return Ok(Some(model.to_owned()));
        }
        let first = self.ranked(input).await?.into_iter().next();
        if let Some(model) = first.and_then(|first| first.takeover.model) {
            return Ok(Some(model));
        }
        match input.project_id {
            Some(project) if !input.reviewing && input.accepts.is_none() => {
                let catalog = self.0.parts.models.catalog().await?;
                self.preferred_model(&catalog, agent_id, project, input.planned)
                    .await
            }
            _ => Ok(None),
        }
    }

    /// Who could take over work a usage limit stopped, as the person picks (the project's rule asks): every account of every
    /// agent the project allows but the one out, in the agents' order and the person's, those the work would `rather` not go
    /// to last, each with the model it would run. Signed out, out of usage or paid per use, an account is still listed, as
    /// it stood: the window says which are free when it asks, and the person's choice may spend their money.
    pub async fn choices(
        &self,
        account_id: Option<&str>,
        project_id: &str,
        rather: &[String],
        planned: Option<Choice<'_>>,
        accepts: Option<&(dyn Fn(Choice<'_>) -> bool + Send + Sync)>,
    ) -> Result<Vec<(String, String, Option<String>)>, ActError> {
        // Turned off, an agent is none of the person's choices either.
        let catalog = self.0.parts.models.catalog().await?;
        let rules = self.rules(Some(project_id)).await?;
        let mut agents = self.0.base.agents.all();
        agents.retain(|agent| offered_by(&catalog, &agent.id).is_none_or(|one| !one.off));
        agents.sort_by_key(|agent| rather.contains(&agent.id));
        let mut found = Vec::new();
        for agent in agents {
            let model = self
                .preferred_model(&catalog, &agent.id, project_id, planned)
                .await?;
            // An account known not to offer the model runs its own default instead: the pair the person picks always runs.
            let lacking = self.lacking(&agent.id, model.as_deref());
            for account in self.allowed(&agent.id, &rules).await? {
                if Some(account.id.as_str()) == account_id {
                    continue;
                }
                let model = model.clone().filter(|_| !lacking.contains(&account.id));
                let choice = Choice {
                    agent_id: &agent.id,
                    model: model.as_deref(),
                };
                if accepts.is_none_or(|accepts| accepts(choice)) {
                    found.push((agent.id.clone(), account.id, model));
                }
            }
        }
        Ok(found)
    }

    /// The agents' models as they are now, to tell whether two choices run the same one by, as the ranking reads it.
    pub async fn same_models(&self) -> Result<SameModels, ActError> {
        Ok(SameModels {
            limits: self.clone(),
            catalog: self.0.parts.models.catalog().await?,
            facts: self.0.parts.facts.all(),
        })
    }

    /// Whether two choices run the same model, against the agents' models as they are now.
    pub async fn same_model(&self, a: Choice<'_>, b: Choice<'_>) -> Result<bool, ActError> {
        Ok(self.same_models().await?.is_same(a, b))
    }
}

/// The agents' models at one moment, which two choices are held to.
pub struct SameModels {
    limits: Limits,
    catalog: Vec<AgentModels>,
    facts: Arc<Facts>,
}

impl SameModels {
    /// Whether two choices run the same model, whichever agents offer it.
    pub fn is_same(&self, a: Choice<'_>, b: Choice<'_>) -> bool {
        let keys = |one| (self.limits).choice_keys(&self.catalog, &self.facts, Some(one));
        let a = keys(a);
        keys(b).iter().any(|key| a.contains(key))
    }
}

/// The models of an agent work may go to; none stands for the agent's own default. A default-only agent can still take
/// work; blocking every offered model cannot.
fn candidates<'a>(
    offered: Option<&'a AgentModels>,
    preferred: Option<&'a str>,
) -> Vec<Option<Named<'a>>> {
    let models = offered.map_or(&[][..], |one| &one.models);
    let available = || {
        models
            .iter()
            .filter(|one| takes_work(offered, Some(&one.id)))
    };
    let known: Vec<_> = available()
        .filter(|one| !is_agent_default(&one.name))
        .map(|one| Some(one.named()))
        .collect();
    if !known.is_empty() {
        known
    } else if available().next().is_some() {
        vec![None]
    } else if models.is_empty() {
        vec![preferred.map(|id| Named { id, name: id })]
    } else {
        Vec::new()
    }
}

/// Within each class of review and room, a different maker wins only among models within five score points of its strongest
/// candidate: compared to that maximum, not pairwise, so the order stays one. The model the work was on, on another agent
/// with usage left, comes before any other: the step stays on the model it was given, a review's maker included, as it was
/// planned so; of those, one not nearly out first.
fn best_first(mut found: Vec<Found>) -> Vec<Found> {
    let class = |one: &Found| (one.takeover.own_work, one.low);
    let strongest: Vec<_> = found.iter().map(|one| (class(one), one.score)).collect();
    let comparable = |one: &Found| {
        let of = strongest.iter().filter(|(other, _)| *other == class(one));
        let most = of
            .map(|(_, score)| *score)
            .fold(f64::NEG_INFINITY, f64::max);
        one.score >= most - 5.0
    };
    let key = |one: &Found| {
        (
            one.is_other,
            !one.same_model,
            one.takeover.own_work,
            one.low,
            !comparable(one),
            one.same_maker,
        )
    };
    found.sort_by(|a, b| {
        key(a)
            .cmp(&key(b))
            .then_with(|| b.score.total_cmp(&a.score))
            .then_with(|| Reverse(a.preferred).cmp(&Reverse(b.preferred)))
    });
    found
}
