//! Where a session asked for starts (`routed` and `elsewhereIfGone`, packages/runtime/src/sessions/sessions.ts): on a model
//! the person turned off for its agent, the same model through another agent with room; and where its agent stopped listing
//! the model as it started, that model through another, one after the other. Never another model unasked while one has it,
//! and a review never on the lead it reviews. The thread says where that isn't where it was asked for.

use std::sync::Arc;

use althar_rt_place::workers::choice::{Choices, WorkerChoice};
use althar_rt_store::items::{At, add_item};
use althar_rt_store::{ActError, Lane, content};
use futures_util::future::BoxFuture;

use super::Core;
use super::errors::{SessionError, SessionFailed};
use super::ports::{Gone, Onward, Route, Routing};
use super::starting::{Asked, Starts};
use super::worker_waits::WAITS;
use crate::thread_place::{ThreadPlace, lead_worker_of, place_of};

/// How one is started on the next agent: its session's id.
pub(super) type Again<'a> =
    &'a (dyn Fn(Starts) -> BoxFuture<'a, Result<String, SessionError>> + Send + Sync);

impl Core {
    /// A thread's project, and on a review's the lead it reviews.
    async fn place(&self, thread_id: &str) -> Result<Option<ThreadPlace>, ActError> {
        let thread = thread_id.to_owned();
        // Whichever leads its task here, read before the store is, which may answer on another thread.
        let live: Vec<(String, String)> = (self.running().iter())
            .map(|(thread, running)| (thread.clone(), running.session_id.clone()))
            .collect();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            place_of(connection, &thread, |lead| {
                let on = live.into_iter().find(|(thread, _)| thread == lead);
                on.map(|(_, session)| session)
            })
        });
        Ok(read.await?)
    }

    /// What the worker a thread's lead runs on can start; none where it runs on this computer.
    pub(super) async fn lead_worker(
        &self,
        thread_id: &str,
    ) -> Result<Option<WorkerChoice>, ActError> {
        let Some(on) = &self.workers else {
            return Ok(None);
        };
        let thread = thread_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            lead_worker_of(connection, &thread)
        });
        let Some(at) = read.await? else {
            return Ok(None);
        };
        let choices = Choices {
            reads: self.reads.clone(),
            workers: Arc::new(on.openings.execution.clone()),
        };
        Ok(Some(choices.at(&at.project_id, at.worker_id).await))
    }

    /// Where a session asked for runs, with what the thread says of it where that isn't as asked. One already on the thread is
    /// left as it is, unless it is being replaced.
    pub(super) async fn routed(
        &self,
        asked: Asked,
        replacing: bool,
    ) -> Result<(Asked, Option<String>), SessionError> {
        if !replacing && self.on(&asked.thread_id).is_some() {
            return Ok((asked, None));
        }
        match self.route_of(&asked, replacing).await {
            Ok(Route::Here) => Ok((asked, None)),
            Ok(Route::Onward { to, said }) => Ok((asked.on(to), Some(said))),
            Ok(Route::Refused(why)) => Err(SessionFailed::said(&asked.agent_id, why).into()),
            Err(error) => {
                tracing::warn!(%error, "Could not read where a model runs; starting as asked");
                Ok((asked, None))
            }
        }
    }

    async fn route_of(&self, asked: &Asked, replacing: bool) -> Result<Route, ActError> {
        let Some(place) = self.place(&asked.thread_id).await? else {
            return Ok(Route::Here);
        };
        let worker = self.lead_worker(&asked.thread_id).await?;
        // One that isn't connected is waited for, and what it has is looked at once it is back.
        if !replacing && worker.as_ref().is_some_and(|worker| !worker.is_connected()) {
            return Ok(Route::Here);
        }
        let routing = Routing {
            agent_id: asked.agent_id.clone(),
            model: asked.model.clone(),
            project_id: place.project_id,
            reviewing: place.lead,
            worker,
        };
        self.agents.route(routing).await
    }

    /// A start whose agent stopped listing its model, and still didn't when asked again a while: handed to another agent that
    /// offers it, as `again` starts one. One that doesn't list it either goes on to the next, the first failure's words kept.
    /// Where none has it, or its thread was stopped meanwhile, the start fails saying what happened.
    pub(super) async fn elsewhere_if_gone(
        self: &Arc<Self>,
        starts: &Starts,
        failed: SessionFailed,
        again: Again<'_>,
    ) -> Result<String, SessionError> {
        let Some(model) = failed.model_gone.clone() else {
            return Err(failed.into());
        };
        let asked = &starts.asked;
        let thread_id = asked.thread_id.as_str();
        let place = self.place(thread_id).await.unwrap_or_default();
        let worker = self.lead_worker(thread_id).await.unwrap_or_default();
        let mut tried: Vec<String> = Vec::new();
        let failing = |more: String| SessionFailed {
            summary: format!("{} {more}", failed.summary),
            ..failed.clone()
        };
        loop {
            if self.calls.stopped_since(thread_id, starts.since) {
                return Err(failed.into());
            }
            let further = match &place {
                None => None,
                Some(place) => {
                    let gone = Gone {
                        agent_id: asked.agent_id.clone(),
                        model: model.clone(),
                        project_id: place.project_id.clone(),
                        reviewing: place.lead.clone(),
                        worker: worker.clone(),
                        besides: tried.clone(),
                    };
                    self.agents.past_gone(gone).await
                }
            };
            let Some(further) = further else {
                if tried.is_empty() {
                    return Err(failing("No other agent with room offers it.".to_owned()).into());
                }
                let mut names = Vec::new();
                for agent in &tried {
                    names.push(self.agents.named(agent, None).await.agent);
                }
                let names = names.join(" and ");
                let more = format!(
                    "{names} stopped listing it too, and no other agent with room offers it."
                );
                return Err(failing(more).into());
            };
            // Its start counts stops from the first one's, and starts nothing once one came.
            let moved = Starts {
                asked: asked.clone().on(further.to.clone()),
                handed_on: true,
                ..starts.clone()
            };
            match again(moved).await {
                Ok(session) => {
                    self.say_routed(thread_id, &session, &further.said).await?;
                    return Ok(session);
                }
                Err(_) if self.calls.stopped_since(thread_id, starts.since) => {
                    return Err(failed.into());
                }
                // That one refused it too, as gone from its list or as never offered by what Althar knew: on to the next.
                Err(SessionError::Failed(other))
                    if other.model_gone.is_some() || other.model_refused.is_some() =>
                {
                    tried.push(further.to.agent_id);
                }
                Err(error) => {
                    let why = match &error {
                        SessionError::Failed(other) => other.summary.clone(),
                        SessionError::Act(error) => error.to_string(),
                    };
                    let more = format!("{} couldn't take it over: {why}", further.agent);
                    return Err(failing(more.trim().to_owned()).into());
                }
            }
        }
    }

    /// Says in a thread where its session went, where that isn't where it was asked for.
    pub(super) async fn say_routed(
        &self,
        thread_id: &str,
        session_id: &str,
        said: &str,
    ) -> Result<(), ActError> {
        let Some(place) = self.place(thread_id).await? else {
            return Ok(());
        };
        let at = At {
            project_id: place.project_id,
            thread_id: thread_id.to_owned(),
            // One that waits for its worker has none yet.
            session_id: (session_id != WAITS).then(|| session_id.to_owned()),
            delivery_id: None,
        };
        let another = said.contains("a different model") || said.contains("no other agent");
        let content = content! { Notice;
            "source" => "runtime",
            "severity" => if another { "warning" } else { "info" },
            "title" => said.to_owned(),
            "handover" => true,
        };
        self.ledger
            .write(None, move |writing| {
                add_item(writing, &at, &content).map(drop)
            })
            .await
    }
}

impl Asked {
    /// The same start, where its work goes instead. The effort asked for goes along.
    pub(super) fn on(self, to: Onward) -> Self {
        let same = to.agent_id == self.agent_id;
        Self {
            account_id: to.account_id.or(self.account_id.filter(|_| same)),
            agent_id: to.agent_id,
            model: to.model,
            ..self
        }
    }
}
