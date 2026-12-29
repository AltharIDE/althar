//! Where work planned for an agent goes: there, or, where that agent can't take it, to another on a plan, by the ranking.

use althar_agents::sign_in::SignInStatus;
use althar_record::Lane;
use althar_rt_store::ActError;
use althar_rt_store::reads::first;
use althar_wire::generated::UsageLimit;

use super::ranking::{Choice, Ranking, Takeover};
use super::ways::through;
use super::{AgentOff, CalledAs, Limits};
use crate::agents::models::names::{Named, model_name};
use crate::agents::models::offered::settings_in;

/// Why an agent can't take work now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The person turned it off as a whole, so its work goes to the next fallback, never to a sign-in.
    Off,
    /// It has no account signed in.
    SignedOut,
    /// It is out of usage.
    Out,
    /// Its model's provider refused its sign-in.
    Refused,
}

/// An agent that can't take work, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unable {
    /// Its name.
    pub agent: String,
    /// Why.
    pub why: Why,
    /// Out of usage, when it is tried again.
    pub until: Option<String>,
    /// Refused, the provider whose sign-in it was, as the person knows it.
    pub provider: Option<String>,
}

/// Where work planned for an agent stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    /// It can run there.
    Fine,
    /// Another agent on a plan takes it instead, and why the planned one can't.
    Instead {
        /// The other.
        to: Takeover,
        /// Why.
        because: Unable,
    },
    /// None can.
    Unable(Unable),
}

/// Work planned for an agent, asked where it stands.
#[derive(Clone, Copy, Debug)]
pub struct WorkStands<'a> {
    /// The agent and model it is planned on.
    pub planned: Choice<'a>,
    /// Its project.
    pub project_id: &'a str,
    /// What the other step runs on: the review's, or the implementation's.
    pub other: Option<Choice<'a>>,
    /// It is a review of the other step, which it never goes to.
    pub reviewing: bool,
}

/// Work asked where it can run.
#[derive(Clone, Copy, Default)]
pub struct Routing<'a> {
    /// The agent.
    pub agent_id: &'a str,
    /// Its model; none for the agent's own default.
    pub model: Option<&'a str>,
    /// Its project.
    pub project_id: &'a str,
    /// What its worker can start, where it runs on one.
    pub accepts: Option<&'a (dyn Fn(Choice<'_>) -> bool + Send + Sync)>,
    /// The other step's, where the work is a review of it: the review never goes to it.
    pub reviewing: Option<Choice<'a>>,
    /// The agent stopped listing the model: it goes elsewhere as one turned off there does.
    pub gone: bool,
    /// Other agents it doesn't go to, as ones that stopped listing it too.
    pub besides: &'a [String],
}

/// Where work goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Routed {
    /// There.
    Here,
    /// To another agent; and why the agent itself can't take it, where that isn't its model alone.
    Elsewhere(Takeover, Option<AgentOff>),
    /// The model is turned off there, and no other agent with room has it.
    Nowhere,
    /// The agent can't take work, on any model, and nothing else can.
    Off(AgentOff),
}

impl Limits {
    /// Why the agent can't take work on the model now; none where it can.
    async fn trouble(
        &self,
        planned: Choice<'_>,
        project_id: &str,
    ) -> Result<Option<Unable>, ActError> {
        let agent_id = planned.agent_id;
        let agent = self.0.base.agents.find(agent_id);
        let name = agent
            .as_ref()
            .map_or(agent_id, |agent| &agent.name)
            .to_owned();
        let because = |why: Why| Unable {
            agent: name.clone(),
            why,
            until: None,
            provider: None,
        };
        // Off, it can't take work whatever its accounts say, and the person is never asked to sign in to it.
        if self.agent_off(agent_id).await? {
            return Ok(Some(because(Why::Off)));
        }
        // With no account at all, as when the person removed its last, nothing of it can run.
        let rules = self.rules(Some(project_id)).await?;
        let open = self.runnable(agent_id, &rules).await?;
        if open.is_empty() {
            return Ok(Some(because(Why::SignedOut)));
        }
        if let Some(out) = self.out(agent_id, Some(project_id)).await? {
            return Ok(Some(Unable {
                until: Some(out.until),
                ..because(Why::Out)
            }));
        }
        let own = match planned.model {
            Some(model) => Some(model.to_owned()),
            None => {
                let catalog = self.0.parts.models.catalog().await?;
                let offered = catalog.into_iter().find(|one| one.agent_id == agent_id);
                offered.and_then(|one| one.model)
            }
        };
        let on = agent.as_deref().zip(own.as_deref());
        let through = on.and_then(|(agent, model)| through(agent, model));
        let Some(through) = through else {
            return Ok(None);
        };
        let mut provider = None;
        for way in open {
            let rows = self.providers(&way.account, &way.check).await;
            let row = rows.into_iter().find(|one| one.id == through);
            match row.filter(|row| row.refused_at.is_some()) {
                None => return Ok(None),
                Some(row) => provider = Some(row.name),
            }
        }
        Ok(provider.map(|provider| Unable {
            provider: Some(provider),
            ..because(Why::Refused)
        }))
    }

    /// Where work planned for an agent stands.
    pub async fn standing(&self, input: WorkStands<'_>) -> Result<Standing, ActError> {
        let Some(stuck) = self.trouble(input.planned, input.project_id).await? else {
            return Ok(Standing::Fine);
        };
        // Out of usage, the project's rule says what happens: only `move` takes the work elsewhere; `wait` and `ask` leave
        // it to the run, which holds for the reset or asks the person, as for any task.
        if stuck.why == Why::Out {
            let rules = self.rules(Some(input.project_id)).await?;
            if rules.usage_limit != UsageLimit::Move {
                return Ok(Standing::Fine);
            }
        }
        let besides = [input.planned.agent_id.to_owned()];
        let ranked = self.ranked(Ranking {
            besides: &besides,
            project_id: Some(input.project_id),
            planned: Some(input.planned),
            other: input.other,
            reviewing: input.reviewing,
            ..Ranking::default()
        });
        Ok(match ranked.await?.into_iter().next() {
            None => Standing::Unable(stuck),
            Some(first) => Standing::Instead {
                to: first.takeover,
                because: stuck,
            },
        })
    }

    /// Where work on the agent's model can run: there, unless the person turned the model off for the agent; then the same
    /// model through another agent with room, or none. Where they turned the agent off as a whole, the same model through
    /// another agent, else the next free model, as a usage fallback takes it: never the agent itself, on any model.
    pub async fn route(&self, input: Routing<'_>) -> Result<Routed, ActError> {
        let choice = Choice {
            agent_id: input.agent_id,
            model: input.model,
        };
        let mut besides = vec![input.agent_id.to_owned()];
        besides.extend_from_slice(input.besides);
        let ranking = Ranking {
            project_id: Some(input.project_id),
            from: Some(choice),
            accepts: input.accepts,
            besides: &besides,
            other: input.reviewing,
            reviewing: input.reviewing.is_some(),
            ..Ranking::default()
        };
        // Turned off, or left with no account to run on: nothing of it can take the work.
        let why = if self.agent_off(input.agent_id).await? {
            Some(AgentOff::Off)
        } else if self.0.parts.accounts.of(input.agent_id).await?.is_empty() {
            Some(AgentOff::NoAccount)
        } else {
            None
        };
        if let Some(why) = why {
            let mut list = self.ranked(ranking).await?;
            let next = list.iter().position(|one| one.same_model).unwrap_or(0);
            if list.is_empty() {
                return Ok(Routed::Off(why));
            }
            let next = list.swap_remove(next);
            let to = Takeover {
                other_model: !next.same_model,
                ..next.takeover
            };
            return Ok(Routed::Elsewhere(to, Some(why)));
        }
        let accepted = input.accepts.is_none_or(|accepts| accepts(choice));
        let Some(model) = input.model else {
            return Ok(if accepted {
                Routed::Here
            } else {
                Routed::Nowhere
            });
        };
        // Read as it is kept, not from the agent's models: asking the agent isn't started for it, and a list a moment stale
        // never moves a lead that is fine where it is. One its agent stopped listing, asked again a while, goes as one
        // turned off does.
        if !input.gone && accepted {
            let of = [input.agent_id.to_owned(), model.to_owned()];
            let off = self.0.base.reads.run(Lane::Interactive, move |connection| {
                let off = "SELECT 1 FROM model_blocks WHERE agent_id = ?1 AND model = ?2";
                first(connection, off, of, |_| Ok(()))
            });
            if off.await?.is_none() {
                return Ok(Routed::Here);
            }
        }
        // Turned off there: the same model through another agent with room, never another model unasked.
        let same = self
            .ranked(ranking)
            .await?
            .into_iter()
            .find(|one| one.same_model);
        Ok(same.map_or(Routed::Nowhere, |same| {
            let to = Takeover {
                other_model: false,
                ..same.takeover
            };
            Routed::Elsewhere(to, None)
        }))
    }

    /// Whether any of these, each an agent and its account, could take work over now: signed in and not out of usage. Paid
    /// per use counts: the person may choose to spend their money, so that is a call of theirs.
    pub async fn can_take_over(&self, choices: &[(String, String)]) -> Result<bool, ActError> {
        for (agent_id, account_id) in choices {
            if self.agent_off(agent_id).await? {
                continue;
            }
            let accounts = self.0.parts.accounts.of(agent_id).await?;
            let Some(account) = accounts.iter().find(|each| each.id == *account_id) else {
                continue;
            };
            let signed_out = self.check(account).await.status == SignInStatus::SignedOut;
            if !signed_out && self.marks_of(account).await?.out.is_none() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// An agent's name, with the account's where it has more than one, and a model's as a list of every agent's models names
    /// it, from the agent's latest settings.
    pub async fn named(
        &self,
        agent_id: &str,
        model: Option<&str>,
        account_id: Option<&str>,
    ) -> Result<CalledAs, ActError> {
        let known = self.0.base.agents.find(agent_id);
        let name = known.map_or_else(|| agent_id.to_owned(), |agent| agent.name.clone());
        let list = self.0.parts.accounts.of(agent_id).await?;
        let account = list
            .iter()
            .find(|each| Some(each.id.as_str()) == account_id);
        let agent = match account.filter(|_| list.len() > 1) {
            Some(account) => format!("{name} ({})", account.name),
            None => name,
        };
        let Some(model) = model else {
            return Ok(CalledAs { agent, model: None });
        };
        let id = agent_id.to_owned();
        let latest = self.0.base.reads.run(Lane::Interactive, move |connection| {
            let latest = "SELECT config FROM provider_sessions WHERE agent_id = ?1 ORDER BY started_at DESC LIMIT 1";
            first(connection, latest, [id], |row| row.get::<_, Option<String>>(0))
        });
        let settings = settings_in(&latest.await?.flatten().unwrap_or_default());
        let offered = settings.iter().find_map(|setting| setting.name_of(model));
        let catalog = self.0.parts.models.catalog().await?;
        let models = catalog.iter().find(|one| one.agent_id == agent_id);
        let models = models.map_or(&[][..], |one| &one.models);
        let listed = models
            .iter()
            .find(|one| one.id == model)
            .map(|one| one.name.as_str());
        let name = listed.or(offered).unwrap_or(model);
        let model = Some(model_name(&agent, Named { id: model, name }));
        Ok(CalledAs { agent, model })
    }
}
