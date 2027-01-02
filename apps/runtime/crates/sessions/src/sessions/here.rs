//! The agents on this computer for its sessions: their accounts, models, plan usage and programs, as the agents' own
//! services have them (`althar_rt_place::agents`; what packages/runtime/src/sessions/{sessions,sessionConnections}.ts ask of
//! Accounts, Limits, Models, PlanUsage and Installs), with the words a thread says of where work went.

use std::sync::Arc;

use althar_agents::connection::{ConfigOption, Transport};
use althar_agents::registry::{Agent, NoLaunch};
use althar_agents::system::Variables;
use althar_agents::usage::UsageWindow;
use althar_record::Lane;
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::accounts::Account;
use althar_rt_place::agents::accounts::limits::off_route::{OFF_WAITS, RoutedWords};
use althar_rt_place::agents::accounts::limits::words::{Onto, back_words, gone_words, route_words};
use althar_rt_place::agents::accounts::limits::{self, CalledAs, Choice, Pick, Ranking, Routed};
use althar_rt_place::agents::models::names::is_agent_default;
use althar_rt_place::agents::models::offered::{is_model, models_of, settings_of, stands_for};
use althar_rt_place::agents::models::preferences::{blocked_models, default_effort, is_agent_off};
use althar_rt_place::agents::reaching::Start;
use althar_rt_place::agents::services::AgentServices;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;

use super::errors::SessionFailed;
use super::ports::{AgentsHere, Further, Gone, Named, Onward, Picking, Route, Routing, SameModel};
use crate::lead_choice::LeadChoice;
use crate::stand_in::{StandIn, StandsInWhy};
use crate::state::options::model_named;

/// This computer's agents, by their services.
#[derive(Clone)]
pub struct Here(AgentServices);

fn choice(lead: &LeadChoice) -> Choice<'_> {
    Choice {
        agent_id: &lead.agent_id,
        model: lead.model.as_deref(),
    }
}

impl Here {
    /// By these.
    pub fn new(services: AgentServices) -> Self {
        Self(services)
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.0.base.reads.run(Lane::Interactive, read).await
    }

    /// An agent and a model by their names, or by their ids where those can't be read: they are for what a thread says.
    async fn called(
        &self,
        agent_id: &str,
        model: Option<&str>,
        account_id: Option<&str>,
    ) -> CalledAs {
        match self.0.limits.named(agent_id, model, account_id).await {
            Ok(called) => called,
            Err(error) => {
                tracing::warn!(agent = agent_id, %error, "Could not read an agent's name");
                CalledAs {
                    agent: agent_id.to_owned(),
                    model: model.map(str::to_owned),
                }
            }
        }
    }

    /// The model turned off there, and no other agent with room having it: the agent's own strongest other one, which the
    /// thread says; never another model unsaid.
    async fn on_another_model(&self, routing: &Routing) -> Result<Route, ActError> {
        let agent_id = routing.agent_id.as_str();
        let limits = &self.0.limits;
        let worker = routing.worker.as_ref();
        let asked = Choice {
            agent_id,
            model: routing.model.as_deref(),
        };
        if let Some(why) = worker.and_then(|worker| worker.refuses(asked)) {
            return Ok(Route::Refused(why));
        }
        let accepts = |choice: Choice<'_>| worker.is_none_or(|worker| worker.accepts(choice));
        let from = limits
            .named(agent_id, routing.model.as_deref(), None)
            .await?;
        let instead = limits
            .model_for(Ranking {
                only: Some(agent_id),
                project_id: Some(&routing.project_id),
                other: routing.reviewing.as_ref().map(choice),
                reviewing: routing.reviewing.is_some(),
                accepts: worker.is_some().then_some(&accepts),
                ..Ranking::default()
            })
            .await?;
        let Some(instead) = instead else {
            let words = route_words(from.who(), None, None);
            // A review with no model left but the lead's own doesn't start: on the agent's default, it could be the lead.
            if routing.reviewing.is_some() {
                return Ok(Route::Refused(format!(
                    "{words} A review never goes to the lead it reviews, so it waits until another model is free."
                )));
            }
            let to = Onward {
                agent_id: agent_id.to_owned(),
                ..Onward::default()
            };
            return Ok(Route::Onward { to, said: words });
        };
        let named = limits.named(agent_id, Some(&instead), None).await?;
        let onto = Onto {
            who: named.who(),
            other_model: true,
        };
        Ok(Route::Onward {
            said: route_words(from.who(), Some(onto), None),
            to: Onward {
                agent_id: agent_id.to_owned(),
                account_id: None,
                model: Some(instead),
                off: false,
            },
        })
    }

    async fn routed(&self, routing: Routing) -> Result<Route, ActError> {
        let limits = &self.0.limits;
        let worker = routing.worker.as_ref();
        let accepts = |choice: Choice<'_>| worker.is_none_or(|worker| worker.accepts(choice));
        let way = limits
            .route(limits::Routing {
                agent_id: &routing.agent_id,
                model: routing.model.as_deref(),
                project_id: &routing.project_id,
                reviewing: routing.reviewing.as_ref().map(choice),
                accepts: worker.is_some().then_some(&accepts),
                ..limits::Routing::default()
            })
            .await?;
        match way {
            Routed::Here => return Ok(Route::Here),
            Routed::Nowhere => return self.on_another_model(&routing).await,
            Routed::Elsewhere(..) | Routed::Off(_) => {}
        }
        let off = matches!(way, Routed::Elsewhere(_, Some(_)));
        let (agent_id, model) = (&routing.agent_id, routing.model.as_deref());
        let from = limits.named(agent_id, model, None).await?;
        let words = limits.routed_words(&from, &way).await?;
        Ok(match (way, words) {
            (Routed::Elsewhere(to, _), RoutedWords::Went(said)) => Route::Onward {
                to: Onward {
                    agent_id: to.agent_id,
                    account_id: Some(to.account_id),
                    model: to.model,
                    off,
                },
                said,
            },
            // Off, and no other free to take the work: it doesn't start, and never asks to sign in to it.
            (_, RoutedWords::Refused(why)) => Route::Refused(why),
            _ => Route::Refused(OFF_WAITS.to_owned()),
        })
    }

    async fn listed(&self, agent_id: &str, model: &str) -> Result<bool, ActError> {
        let catalog = self.0.models.catalog().await?;
        let agent = catalog.iter().find(|one| one.agent_id == agent_id);
        Ok(agent.is_some_and(|one| one.models.iter().any(|one| is_model(model, &one.id))))
    }

    /// `offSwitchedOff`, packages/runtime/src/sessions/state.ts.
    async fn instead_of(
        &self,
        agent: &Agent,
        project_id: &str,
        options: &[ConfigOption],
    ) -> Result<Option<String>, Box<SessionFailed>> {
        let offered = models_of(agent, &settings_of(options), None);
        let Some(current) = offered.model.as_deref() else {
            return Ok(None);
        };
        let id = agent.id.clone();
        let blocked = self.read(move |connection| blocked_models(connection, &id));
        // Where what the person switched off can't be read, it starts where it is, as nothing says it is off.
        let blocked = blocked.await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read the models the person switched off");
            Vec::new()
        });
        let is_blocked = |id: &str| blocked.iter().any(|one| one == id);
        let on = stands_for(&offered.models, Some(current)).unwrap_or(current);
        if !is_blocked(current) && !is_blocked(on) {
            return Ok(None);
        }
        let left = || {
            let models = offered.models.iter();
            models.filter(|one| !is_agent_default(&one.name) && !is_blocked(&one.id))
        };
        let strongest = self.0.limits.model_for(Ranking {
            only: Some(&agent.id),
            project_id: Some(project_id),
            ..Ranking::default()
        });
        let strongest = strongest.await.unwrap_or_default();
        let instead = left()
            .find(|one| Some(&one.id) == strongest.as_ref())
            .or_else(|| left().next());
        if let Some(instead) = instead {
            return Ok(Some(instead.id.clone()));
        }
        let (id, name) = (agent.id.as_str(), agent.name.as_str());
        let model = model_named(agent, options, on);
        let words = format!(
            "{model} is switched off for {name}, and it has no other model on. Switch one on in Settings, or pick another agent."
        );
        Err(Box::new(SessionFailed::said(id, words)))
    }
}

impl AgentsHere for Here {
    fn agent(&self, agent_id: &str) -> Result<Arc<Agent>, ActError> {
        self.0.base.agents.get(agent_id)
    }

    fn pick(&self, picking: Picking) -> BoxFuture<'_, Result<Account, ActError>> {
        Box::pin(async move {
            let limits = &self.0.limits;
            let picked = limits.pick(Pick {
                agent_id: &picking.agent_id,
                project_id: Some(&picking.project_id),
                thread_id: Some(&picking.thread_id),
                account_id: picking.account_id.as_deref(),
                prefer_account_id: picking.prefer_account_id.as_deref(),
                model: picking.model.as_deref(),
                reserve: None,
            });
            picked.await
        })
    }

    fn env(&self, account: &Account) -> Variables {
        self.0.accounts.env(account)
    }

    fn home(&self, agent: &Agent, account: &Account) -> String {
        let computer = &self.0.base.computer;
        let own = self.env(account);
        match own.get(&agent.home.variable) {
            Some(home) => home.to_owned(),
            None => (agent.home).usual(computer, &computer.env, &computer.home),
        }
    }

    fn prepare<'a>(&'a self, account: &'a Account) -> BoxFuture<'a, ()> {
        Box::pin(self.0.accounts.prepare(account))
    }

    fn reach(&self, agent: Arc<Agent>, start: Start) -> BoxFuture<'_, Result<Transport, NoLaunch>> {
        self.0.reaches.reach(agent, start)
    }

    fn install<'a>(&'a self, agent: &'a Agent) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            let installed = self.0.installs.install(agent, None).await;
            installed.map(|()| true).map_err(|failed| failed.reason)
        })
    }

    fn refresh<'a>(&'a self, agent_id: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move { self.0.models.refresh(agent_id) })
    }

    fn listed_lately<'a>(&'a self, agent_id: &'a str, model: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            // What can't be read was never listed.
            self.listed(agent_id, model).await.unwrap_or_default()
        })
    }

    fn model_gone<'a>(&'a self, account: &'a Account, model: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move { self.0.models.gone(&account.id, model) })
    }

    fn named<'a>(&'a self, agent_id: &'a str, model: Option<&'a str>) -> BoxFuture<'a, Named> {
        Box::pin(async move {
            let CalledAs { agent, model } = self.called(agent_id, model, None).await;
            Named { agent, model }
        })
    }

    fn route(&self, routing: Routing) -> BoxFuture<'_, Result<Route, ActError>> {
        Box::pin(self.routed(routing))
    }

    fn past_gone(&self, gone: Gone) -> BoxFuture<'_, Option<Further>> {
        Box::pin(async move {
            let worker = gone.worker.as_ref();
            let accepts = |choice: Choice<'_>| worker.is_none_or(|worker| worker.accepts(choice));
            let route = self.0.limits.route(limits::Routing {
                agent_id: &gone.agent_id,
                model: Some(&gone.model),
                project_id: &gone.project_id,
                reviewing: gone.reviewing.as_ref().map(choice),
                gone: true,
                besides: &gone.besides,
                accepts: worker.is_some().then_some(&accepts),
            });
            let to = match route.await {
                Ok(Routed::Elsewhere(to, _)) => to,
                Ok(_) => return None,
                Err(error) => {
                    tracing::warn!(%error, "Could not look for another agent with a model gone from its own");
                    return None;
                }
            };
            let onto = self
                .called(&to.agent_id, to.model.as_deref(), Some(&to.account_id))
                .await;
            // Named as the agent taking it over lists it: the one it went from no longer does.
            let from = CalledAs {
                model: Some(onto.model.clone().unwrap_or(gone.model)),
                ..self.called(&gone.agent_id, None, None).await
            };
            Some(Further {
                said: gone_words(from.who(), &onto.agent),
                agent: onto.agent,
                to: Onward {
                    agent_id: to.agent_id,
                    account_id: Some(to.account_id),
                    model: to.model,
                    off: false,
                },
            })
        })
    }

    fn same_model(&self) -> BoxFuture<'_, Result<SameModel, ActError>> {
        Box::pin(async move {
            let models = self.0.limits.same_models().await?;
            let same = move |a: &LeadChoice, b: &LeadChoice| models.is_same(choice(a), choice(b));
            Ok(Box::new(same) as SameModel)
        })
    }

    fn spent<'a>(
        &'a self,
        lead: &'a StandIn,
        project_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, ActError>> {
        Box::pin(async move {
            let (account, model) = (lead.account_id.as_deref(), lead.model.as_deref());
            let limits = &self.0.limits;
            let out = limits.spent(&lead.agent_id, account, model, project_id);
            Ok(out.await?.map(|out| out.until))
        })
    }

    fn back_words<'a>(
        &'a self,
        given: &'a StandIn,
        stood_in: &'a LeadChoice,
        account_id: Option<&'a str>,
    ) -> BoxFuture<'a, String> {
        Box::pin(async move {
            let account = given.account_id.as_deref();
            let stalled = given.why == Some(StandsInWhy::Stall);
            let given = (self.called(&given.agent_id, given.model.as_deref(), account)).await;
            let model = stood_in.model.as_deref();
            let stand_in = self.called(&stood_in.agent_id, model, account_id).await;
            back_words(given.who(), stand_in.who(), stalled)
        })
    }

    fn instead_of_switched_off<'a>(
        &'a self,
        agent: &'a Agent,
        project_id: &'a str,
        options: &'a [ConfigOption],
    ) -> BoxFuture<'a, Result<Option<String>, Box<SessionFailed>>> {
        Box::pin(self.instead_of(agent, project_id, options))
    }

    fn default_effort<'a>(
        &'a self,
        agent_id: &'a str,
        model: &'a str,
    ) -> BoxFuture<'a, Option<String>> {
        let (agent_id, model) = (agent_id.to_owned(), model.to_owned());
        Box::pin(async move {
            let set = self.read(move |connection| default_effort(connection, &agent_id, &model));
            // An effort is no reason not to start.
            set.await.unwrap_or_else(|error| {
                tracing::warn!(%error, "Could not read a model's default effort");
                None
            })
        })
    }

    fn sign_in_fault<'a>(&'a self, account: &'a Account) -> BoxFuture<'a, bool> {
        Box::pin(self.0.plan_usage.sign_in_fault(&account.id))
    }

    fn heard<'a>(&'a self, account: &'a Account, windows: Vec<UsageWindow>) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let usage = &self.0.plan_usage;
            usage.heard(&account.id, &account.agent_id, &windows).await;
        })
    }

    fn is_off<'a>(&'a self, agent_id: &'a str) -> BoxFuture<'a, Result<bool, ActError>> {
        let id = agent_id.to_owned();
        Box::pin(async move {
            let off = self.read(move |connection| is_agent_off(connection, &id));
            Ok(off.await?)
        })
    }

    fn out_until<'a>(
        &'a self,
        account: &'a Account,
    ) -> BoxFuture<'a, Result<Option<String>, ActError>> {
        Box::pin(async move {
            let out = self.0.limits.out_account(&account.id).await?;
            Ok(out.map(|out| out.until))
        })
    }

    fn nearly_out<'a>(
        &'a self,
        lead: &'a StandIn,
        project_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, ActError>> {
        Box::pin(async move {
            let model = lead.model.as_deref();
            let limits = &self.0.limits;
            let low = limits.nearly_out(&lead.agent_id, Some(project_id), model);
            Ok(low.await?.and_then(|low| low.resets_at))
        })
    }

    fn reached_its_limit<'a>(&'a self, account: &'a Account) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let ids = [account.id.clone()];
            if let Err(error) = self.0.plan_usage.refresh(&ids, true).await {
                tracing::warn!(%error, "Could not refresh usage after a limit");
            }
        })
    }
}
