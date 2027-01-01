//! A session's agent set to another model, or another effort, between its turns (`setModel`, `setEffort` and `settleLead`,
//! packages/runtime/src/sessions/sessions.ts), as the composer's pickers do. One it won't take stays as it is, said with why.

use std::sync::Arc;

use althar_agents::failures::AgentError;
use althar_agents::registry::Source;
use althar_record::{fields, set};
use althar_rt_place::agents::accounts::limits::Choice;
use althar_rt_store::items::add_item;
use althar_rt_store::{ActError, content};

use super::running::Running;
use super::start_words::agent_said;
use super::{Core, Sessions};
use crate::lead_choice::LeadChoice;
use crate::state::options::{model_named, option_value};

/// Why a model or an effort stays as it is.
#[derive(Debug)]
enum Unset {
    /// The agent refused it: what that says to a person.
    Refused(String),
    Failed(ActError),
}

impl From<ActError> for Unset {
    fn from(error: ActError) -> Self {
        Self::Failed(error)
    }
}

/// Reads as setting its agent for as long as it is held, so a choice made meanwhile is kept, and set after.
struct Setting(Arc<Running>);

impl Setting {
    fn of(running: &Arc<Running>) -> Self {
        running.now().setting_lead = true;
        Self(running.clone())
    }
}

impl Drop for Setting {
    fn drop(&mut self) {
        self.0.now().setting_lead = false;
    }
}

impl Sessions {
    /// Sets the agent running on a thread to a model, as a step on it asks for: whether it took it. What it is on then is what
    /// the agent says it took, which may not be what was asked for.
    pub async fn set_model(&self, thread_id: &str, model: &str) -> bool {
        let Some(running) = self.0.on(thread_id) else {
            return false;
        };
        let _choosing = running.lead_lock.lock().await;
        let _setting = Setting::of(&running);
        let set = self.0.set_model(&running, model).await;
        if let Err(unset) = &set {
            tracing::warn!(?unset, "An agent wouldn’t move to its step’s model");
        }
        set.is_ok()
    }
}

impl Core {
    /// Sets a session's agent to the model and effort chosen, where they aren't what it is on. Whoever calls it holds its
    /// `lead_lock`.
    pub(super) async fn settle_lead(&self, running: &Arc<Running>, next: &LeadChoice) {
        let _setting = Setting::of(running);
        let on = self.runs_on(&running.session_id).await;
        let (model, effort) = on.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read what a session runs on");
            Default::default()
        });
        if let Some(asked) = next.model.as_deref().filter(|_| next.model != model)
            && let Err(unset) = self.set_model(running, asked).await
        {
            self.say_unset(running, "its model", unset).await;
        }
        if let Some(asked) = next.effort.as_deref().filter(|_| next.effort != effort)
            && let Err(unset) = self.set_effort(running, asked).await
        {
            self.say_unset(running, "its effort", unset).await;
        }
    }

    async fn say_unset(&self, running: &Running, what: &str, unset: Unset) {
        let why = match unset {
            Unset::Refused(why) => why,
            Unset::Failed(error) => {
                tracing::warn!(%error, "Could not set a lead as chosen");
                "it wouldn’t change.".to_owned()
            }
        };
        let title = format!("{} stays on {what} as it is: {why}", running.agent.name);
        if let Err(error) = self.say_set(running, "warning", title).await {
            tracing::warn!(%error, "Could not say that a lead stays as it is");
        }
    }

    async fn say_set(
        &self,
        running: &Running,
        severity: &'static str,
        title: String,
    ) -> Result<(), ActError> {
        let (at, said) = (
            running.at(None),
            content! { Notice; "source" => "runtime", "severity" => severity, "title" => title },
        );
        self.ledger
            .write(None, move |writing| add_item(writing, &at, &said).map(drop))
            .await
    }

    async fn set_model(&self, running: &Arc<Running>, asked: &str) -> Result<(), Unset> {
        let (agent, session) = (&running.agent, &running.session);
        let effort_id = agent.options.effort.as_deref();
        let worker = self.lead_worker(running.thread_id()).await?;
        let choice = Choice {
            agent_id: &agent.id,
            model: Some(asked),
        };
        if let Some(why) = worker.and_then(|worker| worker.refuses(choice)) {
            return Err(Unset::Refused(why));
        }
        let was = option_value(&session.options(), effort_id).map(str::to_owned);
        let set = session.set_option(&agent.options.model, asked).await;
        set.map_err(|error| refused(running, &error))?;
        // It keeps its effort where the model offers it, as most agents do by themselves; else the person's default for it, or
        // its own.
        self.settle_effort(agent, session, was.as_deref()).await;
        let options = session.options();
        // What the agent says it is on now, which is what the thread says too, whatever was asked for.
        let model = option_value(&options, Some(&agent.options.model)).unwrap_or(asked);
        let effort = option_value(&options, effort_id).map(str::to_owned);
        let title = format!("Model changed to {}.", model_named(agent, &options, model));
        let (keeper, of) = (self.keeper.clone(), running.clone());
        let (model, asked) = (model.to_owned(), asked.to_owned());
        let kept = self.ledger.write(None, move |writing| {
            let (id, project) = (of.session_id.as_str(), of.project_id());
            let on = set!("provider_sessions"; "model" => model.clone(), "effort" => effort);
            let revision = writing.change(id, &on)?;
            let payload = fields! {
                "model" => model.clone(),
                "asked" if (asked != model).then_some(asked),
            };
            let kind = "provider_session.model_changed";
            Ok::<_, ActError>(keeper.session_fact(writing, project, id, revision, kind, payload)?)
        });
        kept.await?;
        self.say_set(running, "info", title).await?;
        Ok(())
    }

    async fn set_effort(&self, running: &Arc<Running>, asked: &str) -> Result<(), Unset> {
        let Some(effort_id) = running.agent.options.effort.as_deref() else {
            return Err(Unset::Refused("It offers no choice of effort.".to_owned()));
        };
        let set = running.session.set_option(effort_id, asked).await;
        let options = set.map_err(|error| refused(running, &error))?;
        let on = option_value(&options, Some(effort_id)).map(str::to_owned);
        let choices = options.iter().find(|option| option.id == effort_id);
        let named = choices.and_then(|option| option.choices.iter().find(|one| one.value == asked));
        let name = named.map_or(asked, |named| named.name.as_str());
        let title = format!("Effort changed to {}.", name.to_lowercase());
        let (keeper, of, asked) = (self.keeper.clone(), running.clone(), asked.to_owned());
        let kept = self.ledger.write(None, move |writing| {
            let (id, project) = (of.session_id.as_str(), of.project_id());
            let revision = writing.change(id, &set!("provider_sessions"; "effort" => on))?;
            let (kind, payload) = (
                "provider_session.effort_changed",
                fields! { "effort" => asked },
            );
            Ok::<_, ActError>(keeper.session_fact(writing, project, id, revision, kind, payload)?)
        });
        kept.await?;
        self.say_set(running, "info", title).await?;
        Ok(())
    }
}

fn refused(running: &Running, error: &AgentError) -> Unset {
    Unset::Refused(agent_said(error, running.agent.source == Source::Bundled))
}
