//! A thread handed to a fresh session (`handOver` and `cannotCarryOn`, packages/runtime/src/sessions/sessions.ts). A lost
//! one's: its agent no longer has the conversation, so a new session of the same agent takes the thread, briefed from
//! Althar's records with what waits; or, where none can, the thread says so and the lost one stops, rather than fail every
//! message in silence. And one whose folder moved: an agent's session can't follow it, so a fresh one starts there.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use althar_agents::registry::Agent;
use althar_kit::background::panic_said;
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::accounts::Account;
use althar_rt_place::agents::accounts::limits::off_route::OFF_WAITS;
use althar_rt_store::items::{Content, add_item};
use althar_rt_store::live::TurnStopper;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, content};
use futures_util::FutureExt as _;

use super::Core;
use super::activating::Taking;
use super::calls::StartCall;
use super::connecting::Connecting;
use super::errors::{SessionError, panicked_starting};
use super::handing::Handing;
use super::loading::{Loaded, Loading};
use super::ports::{Picking, Route, Routing};
use super::running::{Running, StopReason, StopRequest, TurnNow};
use super::starting::{Asked, Starts};
use crate::briefs::opening::{Replaced, turn_at};
use crate::lead_choice::LeadChoice;
use crate::never_started::Unstarted;
use crate::state::thread::{Brief, Starting, ThreadContext, Why};
use crate::state::words::{lost_words, started_afresh_words};

/// What a session runs on, as it is recorded.
type RunsOn = (Option<String>, Option<String>);

/// Why a fresh session takes a thread.
pub(super) enum Afresh {
    /// Its agent no longer has the conversation: what it said of that.
    Lost(String),
    /// Its folder moved.
    Moved,
}

/// What a fresh session starts on, in a lost one's place.
struct Fresh {
    agent: Arc<Agent>,
    account: Account,
    model: Option<String>,
    effort: Option<String>,
    /// What the thread says of it.
    said: String,
}

impl Core {
    /// Hands a session's thread to a fresh one, by work of its own: it takes no more turns from here.
    pub(super) fn hand_over(self: &Arc<Self>, running: &Arc<Running>, why: Afresh) {
        running.now().handing_over = true;
        // Asked for here: a stop that comes before it has begun calls it off too.
        let (asked, since) = self.calls.asked(running.thread_id());
        let (core, of) = (self.clone(), running.clone());
        let handing = async move {
            let _asked = asked;
            let handing = core.hands_over(&of, &why, since);
            core.locks.with_lock(of.thread_id(), handing).await;
        };
        self.background
            .fork("Sessions.handOver", &self.closing, handing);
    }

    /// Under the thread's lock.
    async fn hands_over(self: &Arc<Self>, previous: &Arc<Running>, why: &Afresh, since: u64) {
        let thread_id = previous.thread_id();
        // Stopped or replaced while it waited: nothing is left to hand over.
        let stopping = previous.now().stopping;
        if stopping || !self.is_on(previous) || self.calls.stopped_since(thread_id, since) {
            return;
        }
        let call = self.calls.start(thread_id, since);
        let (mut made, mut under_way) = (None, None);
        let afresh = self.starts_afresh(previous, why, call, &mut made, &mut under_way);
        let handing = AssertUnwindSafe(afresh.boxed());
        let handed = handing.catch_unwind().await.unwrap_or_else(|panicked| {
            Err(panicked_starting(&previous.agent.id, &panic_said(&*panicked)).into())
        });
        let Err(error) = handed else {
            return;
        };
        tracing::warn!(thread = thread_id, %error, "Could not hand a session to a fresh one");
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
            let stopped =
                StopRequest::Completed(StopReason::Stopped(self.calls.stopper(thread_id)));
            self.stop_running(previous, stopped).await;
            return;
        }
        match why {
            Afresh::Lost(said) => self.cannot_carry_on(previous, said).await,
            // Its start failed and said why. What waits is kept for a later try in the new folder, and what was picked for it
            // meanwhile.
            Afresh::Moved => {
                {
                    let mut now = previous.now();
                    now.moves.moved = true;
                    now.handing_over = false;
                }
                match under_way {
                    Some(handing) => {
                        (self.handed_back(previous, &handing.to, handing.picked())).await;
                    }
                    None => self.applies_lead(previous),
                }
            }
        }
    }

    async fn starts_afresh(
        self: &Arc<Self>,
        previous: &Arc<Running>,
        why: &Afresh,
        call: StartCall,
        made: &mut Option<Unstarted>,
        under_way: &mut Option<Arc<Handing>>,
    ) -> Result<(), SessionError> {
        let thread_id = previous.thread_id();
        if let ThreadContext::Reviewer(_) = &previous.thread {
            if let Afresh::Lost(said) = why {
                self.cannot_carry_on(previous, said).await;
            }
            return Ok(());
        }
        // Read as it stands now: a task with any move, branch or pull request, and the copies a coordinator is held to.
        let loaded = self.load_thread(thread_id, Loading::Beside).await?;
        // Written first: the old session takes no more turns, so the record already holds everything it did.
        let agent_id = previous.agent.id.as_str();
        let lost = matches!(why, Afresh::Lost(_));
        let left = self.left_undone(thread_id, Some(previous), None);
        let goes_on = call.unless_off(agent_id, left).await?;
        let why_written = Why::Handover { lost };
        let written = self.brief_of(loaded.thread.clone(), why_written, goes_on);
        let brief = call.unless_off(agent_id, written).await?;
        let fresh = match self.fresh_for(previous, why, &loaded).await? {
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
        let handing = self.handings.begin(thread_id, to, Some(previous));
        *under_way = Some(handing.handing());
        let session_id = self
            .begin(&starts, &loaded, &fresh.agent.id, &fresh.account)
            .await?;
        let coordinator = matches!(loaded.thread, ThreadContext::Coordinator(_));
        let connecting = Connecting {
            loaded,
            session_id: session_id.clone(),
            agent: fresh.agent,
            account: fresh.account,
            model: fresh.model,
            effort: fresh.effort,
        };
        *made = Some(connecting.unstarted());
        let connected = self.connect(&connecting, &call).await?;
        self.stop_running(previous, StopRequest::Superseded(session_id.clone()))
            .await;
        let notice = content! { Notice;
            "source" => "runtime", "severity" => "info", "title" => fresh.said,
        };
        let said = async {
            self.runs_on_from_here(&connected).await?;
            self.say_of(previous, &session_id, notice).await
        };
        if let Err(error) = said.await {
            tracing::warn!(%error, "Could not say that a session started afresh");
        }
        let blocked = previous.now().blocked.take();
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
            handing: Some(handing),
        };
        self.activate(connected, taking, call).await?;
        *made = None;
        Ok(())
    }

    /// Whether a session another takes the place of leaves undone what it was asked, with the turn that itself cut short.
    pub(super) async fn left_undone(
        &self,
        thread_id: &str,
        previous: Option<&Arc<Running>>,
        cut: Option<String>,
    ) -> Result<bool, SessionError> {
        let replaced = previous.map(|previous| {
            let now = previous.now();
            Replaced {
                session_id: previous.session_id.clone(),
                begins: now.brief.is_some() && !now.waits_to_be_asked(),
                cut,
            }
        });
        Ok(self.briefs.left_undone(thread_id, replaced).await?)
    }

    /// The turn a session is at, if any, a compaction too: none where the person asked it to stop, as that leaves nothing to
    /// go on with.
    pub(super) async fn turn_cut(&self, running: &Running) -> Result<Option<String>, ReadError> {
        let by_person = |turn: &TurnNow| turn.stopped_by == Some(TurnStopper::Person);
        if running.now().turn.as_ref().is_some_and(by_person) {
            return Ok(None);
        }
        let session = running.session_id.clone();
        let read = move |connection: &Connection| turn_at(connection, &session);
        self.reads.run(Lane::Interactive, read).await
    }

    /// What a fresh session starts on in another's place: what that ran on, or was picked for where it moved; its agent turned
    /// off since, where its work goes now, never on that agent again. Why it can't, where nothing can take it.
    async fn fresh_for(
        &self,
        previous: &Running,
        why: &Afresh,
        loaded: &Loaded,
    ) -> Result<Result<Fresh, String>, ActError> {
        let (mut model, mut effort) = self.runs_on(&previous.session_id).await?;
        let agent = &previous.agent;
        let mut said = started_afresh_words(&agent.name);
        if let Afresh::Moved = why {
            said = format!("Started {} afresh in its new folder.", agent.name);
            // Moved to where its model isn't offered, it starts on the one the person picked for there.
            if let Some(picked) = previous.now().moves.moved_lead.clone() {
                (model, effort) = (picked.model.or(model), picked.effort.or(effort));
            }
        }
        if !self.agents.is_off(&agent.id).await? {
            return Ok(Ok(Fresh {
                agent: agent.clone(),
                account: previous.account.clone(),
                model,
                effort,
                said,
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
            worker: self.lead_worker(running.thread_id()).await?,
        };
        self.agents.route(routing).await
    }

    /// What a session runs on, its model and its effort.
    pub(super) async fn runs_on(&self, session_id: &str) -> Result<RunsOn, ReadError> {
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

    pub(super) async fn say_of(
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
}
