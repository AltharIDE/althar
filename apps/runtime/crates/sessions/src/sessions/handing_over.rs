//! A lost session's thread handed to a fresh one (`handOver` and `cannotCarryOn`, packages/runtime/src/sessions/sessions.ts):
//! its agent no longer has the conversation, so a new session of the same agent takes the thread, briefed from Althar's
//! records with what waits; or, where none can, the thread says so and the lost one stops, rather than fail every message in
//! silence. And what waits for an agent the person turned off, which the thread says.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use althar_agents::registry::Agent;
use althar_kit::background::panic_said;
use althar_rt_place::agents::accounts::Account;
use althar_rt_place::agents::accounts::limits::off_route::OFF_WAITS;
use althar_rt_store::items::{Content, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, content};
use futures_util::FutureExt as _;

use super::Core;
use super::activating::Taking;
use super::calls::StartCall;
use super::connecting::Connecting;
use super::errors::{SessionError, panicked_starting};
use super::loading::{Loaded, Loading};
use super::ports::{Picking, Route, Routing};
use super::running::{Running, StopReason, StopRequest};
use super::starting::{Asked, Starts};
use crate::briefs::opening::Replaced;
use crate::lead_choice::LeadChoice;
use crate::never_started::Unstarted;
use crate::state::thread::{Brief, Starting, ThreadContext, Why};
use crate::state::words::{lost_words, started_afresh_words};

/// What a session runs on, as it is recorded.
type RunsOn = (Option<String>, Option<String>);

/// What a fresh session starts on, in a lost one's place.
struct Fresh {
    agent: Arc<Agent>,
    account: Account,
    model: Option<String>,
    effort: Option<String>,
    /// What the thread says of it.
    said: String,
}

/// What a thread says of an agent turned off that other agents could stand in for.
fn turned_off(agent: &str) -> String {
    format!("{agent} is turned off. What you said waits until it is turned on again.")
}

impl Core {
    /// Hands a lost session's thread to a fresh one, by work of its own: it takes no more turns from here.
    pub(super) fn hand_over_lost(self: &Arc<Self>, running: &Arc<Running>, said: String) {
        running.now().handing_over = true;
        // Asked for here: a stop that comes before it has begun calls it off too.
        let (asked, since) = self.calls.asked(running.thread_id());
        let (core, of) = (self.clone(), running.clone());
        let handing = async move {
            let _asked = asked;
            let handing = core.hands_over(&of, &said, since);
            core.locks.with_lock(of.thread_id(), handing).await;
        };
        self.background
            .fork("Sessions.handOver", &self.closing, handing);
    }

    fn is_on(&self, running: &Arc<Running>) -> bool {
        (self.on(running.thread_id())).is_some_and(|on| Arc::ptr_eq(&on, running))
    }

    /// Under the thread's lock.
    async fn hands_over(self: &Arc<Self>, previous: &Arc<Running>, said: &str, since: u64) {
        let thread_id = previous.thread_id();
        // Stopped or replaced while it waited: nothing is left to hand over.
        let stopping = previous.now().stopping;
        if stopping || !self.is_on(previous) || self.calls.stopped_since(thread_id, since) {
            return;
        }
        let call = self.calls.start(thread_id, since);
        let mut made = None;
        let handing = AssertUnwindSafe(self.starts_afresh(previous, said, call, &mut made));
        let handed = handing.catch_unwind().await.unwrap_or_else(|panicked| {
            Err(panicked_starting(&previous.agent.id, &panic_said(&*panicked)).into())
        });
        let Err(error) = handed else {
            return;
        };
        tracing::warn!(thread = thread_id, %error, "Could not hand a lost session to a fresh one");
        if let Some(unstarted) = made
            && !error.is_quit()
        {
            self.never_started.record(unstarted, &error);
        }
        // Quitting, it is stopped with all the others, and the next launch carries on what waits.
        if !self.is_on(previous) || self.calls.are_closed() {
            return;
        }
        if self.calls.stopped_since(thread_id, since) {
            // Stopped as it was handed over, its stop having answered: it stops, as the stop asked.
            let stopped = StopRequest::Completed(StopReason::Stopped);
            self.stop_running(previous, stopped).await;
        } else {
            self.cannot_carry_on(previous, said).await;
        }
    }

    async fn starts_afresh(
        self: &Arc<Self>,
        previous: &Arc<Running>,
        said: &str,
        call: StartCall,
        made: &mut Option<Unstarted>,
    ) -> Result<(), SessionError> {
        let thread_id = previous.thread_id();
        if let ThreadContext::Reviewer(_) = &previous.thread {
            self.cannot_carry_on(previous, said).await;
            return Ok(());
        }
        // Read as it stands now: a task with any move, branch or pull request, and the copies a coordinator is held to.
        let loaded = self.load_thread(thread_id, Loading::Beside).await?;
        // Written first: the old session takes no more turns, so the record already holds everything it did.
        let agent_id = previous.agent.id.as_str();
        let replaced = {
            let now = previous.now();
            Replaced {
                session_id: previous.session_id.clone(),
                begins: now.brief.is_some() && !now.waits_to_be_asked(),
                cut: None,
            }
        };
        let left = async {
            let left = self.briefs.left_undone(thread_id, Some(replaced)).await;
            left.map_err(SessionError::from)
        };
        let goes_on = call.unless_off(agent_id, left).await?;
        let why = Why::Handover { lost: true };
        let brief = self.write_brief(loaded.thread.clone(), why, goes_on);
        let written = async {
            let written = brief.join().await.done();
            written
                .unwrap_or_else(|| Err(ReadError::Owed("a brief")))
                .map_err(SessionError::from)
        };
        let brief = call.unless_off(agent_id, written).await?;
        let fresh = match self.fresh_for(previous, &loaded).await? {
            Ok(fresh) => fresh,
            Err(refused) => {
                self.cannot_carry_on(previous, &refused).await;
                return Ok(());
            }
        };
        let starts = Starts {
            asked: Asked {
                thread_id: thread_id.to_owned(),
                agent_id: fresh.agent.id.clone(),
                model: fresh.model.clone(),
                effort: fresh.effort.clone(),
                account_id: Some(fresh.account.id.clone()),
            },
            // Started afresh, a stand-in still stands in for the lead it was given.
            stands_in: self.stands_in(&previous.session_id).await?,
            ..Starts::default()
        };
        call.still_wanted(agent_id)?;
        let to = LeadChoice {
            agent_id: fresh.agent.id.clone(),
            model: fresh.model.clone(),
            effort: fresh.effort.clone(),
        };
        let picked = previous.now().next_lead.clone();
        let handing = self.handings.begin(thread_id, to, picked);
        let session_id = self
            .begin(&starts, &loaded, &fresh.agent.id, &fresh.account)
            .await?;
        *made = Some(Unstarted {
            project_id: loaded.thread.project_id().to_owned(),
            thread_id: thread_id.to_owned(),
            session_id: session_id.clone(),
            agent_id: fresh.agent.id.clone(),
            agent_name: fresh.agent.name.clone(),
            model: fresh.model.clone(),
            effort: fresh.effort.clone(),
        });
        let coordinator = matches!(loaded.thread, ThreadContext::Coordinator(_));
        let connecting = Connecting {
            loaded,
            session_id: session_id.clone(),
            agent: fresh.agent,
            account: fresh.account,
            model: fresh.model,
            effort: fresh.effort,
        };
        let connected = self.connect(&connecting, &call).await?;
        self.stop_running(previous, StopRequest::Superseded(session_id.clone()))
            .await;
        let notice = content! { Notice;
            "source" => "runtime", "severity" => "info", "title" => fresh.said,
        };
        if let Err(error) = self.say_of(previous, &session_id, notice).await {
            tracing::warn!(%error, "Could not say that a lost session started afresh");
        }
        let (blocked, next_lead) = {
            let mut now = previous.now();
            (now.blocked.take(), now.next_lead.take())
        };
        let closing = match coordinator {
            true => "Carry the conversation on from where it stands.",
            false => "Carry on with the task from where it stands.",
        };
        let taking = Taking {
            brief: Brief {
                closing: closing.to_owned(),
                starting: Some(Starting::Handover),
                ..Brief::from(brief)
            },
            blocked,
            next_lead,
            handing: Some(handing),
        };
        self.activate(connected, taking, call).await?;
        *made = None;
        Ok(())
    }

    /// What a fresh session starts on in a lost one's place: what that ran on; its agent turned off since, where its work goes
    /// now, never on that agent again. Why it can't, where nothing can take it.
    async fn fresh_for(
        &self,
        previous: &Running,
        loaded: &Loaded,
    ) -> Result<Result<Fresh, String>, ActError> {
        let (model, effort) = self.runs_on(&previous.session_id).await?;
        let agent = &previous.agent;
        if !self.agents.is_off(&agent.id).await? {
            return Ok(Ok(Fresh {
                agent: agent.clone(),
                account: previous.account.clone(),
                model,
                effort,
                said: started_afresh_words(&agent.name),
            }));
        }
        let project_id = loaded.thread.project_id();
        let (to, said) = match self.off_route(previous, model).await? {
            Route::Onward { to, said } => (to, said),
            Route::Refused(why) => return Ok(Err(why)),
            Route::Here => return Ok(Err(OFF_WAITS.to_owned())),
        };
        let picking = Picking {
            agent_id: to.agent_id.clone(),
            project_id: project_id.to_owned(),
            thread_id: previous.thread_id().to_owned(),
            account_id: to.account_id,
            prefer_account_id: None,
            model: to.model.clone(),
        };
        Ok(Ok(Fresh {
            agent: self.agents.agent(&to.agent_id)?,
            account: self.agents.pick(picking).await?,
            model: to.model,
            effort: None,
            said,
        }))
    }

    async fn off_route(&self, running: &Running, model: Option<String>) -> Result<Route, ActError> {
        let routing = Routing {
            agent_id: running.agent.id.clone(),
            model,
            project_id: running.project_id().to_owned(),
            reviewing: None,
        };
        self.agents.route(routing).await
    }

    async fn runs_on(&self, session_id: &str) -> Result<RunsOn, ReadError> {
        let session = session_id.to_owned();
        let on = self.reads.run(Lane::Interactive, move |connection| {
            let on = "SELECT model, effort FROM provider_sessions WHERE id = ?1";
            first(connection, on, [session], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
        });
        Ok(on.await?.unwrap_or_default())
    }

    /// A lost session that isn't started afresh: said plainly with the agent's own words under it, and the session stopped,
    /// so that trying again starts a fresh one rather than send to it again. What waits is kept.
    async fn cannot_carry_on(self: &Arc<Self>, previous: &Arc<Running>, said: &str) {
        let notice = content! { Notice;
            "source" => "agent",
            "severity" => "error",
            "title" => lost_words(&previous.agent.name),
            "description" if (!said.is_empty()).then(|| said.to_owned()),
            "failure" => "session_lost",
        };
        if let Err(error) = self.say_of(previous, &previous.session_id, notice).await {
            tracing::warn!(%error, "Could not say that a session was lost");
        }
        self.stop_running(previous, StopRequest::Completed(StopReason::Settled))
            .await;
    }

    async fn say_of(
        &self,
        running: &Running,
        session_id: &str,
        said: Content,
    ) -> Result<(), ActError> {
        let mut at = running.at(None);
        at.session_id = Some(session_id.to_owned());
        self.ledger
            .write(None, move |writing| add_item(writing, &at, &said).map(drop))
            .await
    }

    /// Whether what waits on a session does because its agent is turned off (`leaveOne`). Its thread says so once.
    pub(super) async fn waits_turned_off(&self, running: &Running) -> Result<bool, ActError> {
        if !self.agents.is_off(&running.agent.id).await? {
            running.now().off_tried = false;
            return Ok(false);
        }
        if std::mem::replace(&mut running.now().off_tried, true) {
            return Ok(true);
        }
        let (model, _) = self.runs_on(&running.session_id).await?;
        let title = match self.off_route(running, model).await {
            Ok(Route::Refused(why)) => why,
            // Handing a live session's thread on is owed.
            Ok(Route::Onward { .. } | Route::Here) => turned_off(&running.agent.name),
            Err(error) => {
                tracing::warn!(%error, "Could not read where the work of an agent turned off goes");
                turned_off(&running.agent.name)
            }
        };
        let notice = content! { Notice;
            "source" => "runtime", "severity" => "warning", "title" => title, "handover" => true,
        };
        if let Err(error) = self.say_of(running, &running.session_id, notice).await {
            tracing::warn!(%error, "Could not say that an agent is turned off");
        }
        Ok(true)
    }
}
