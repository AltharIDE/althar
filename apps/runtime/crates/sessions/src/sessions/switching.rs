//! A thread handed to another agent, or to the same one afresh (`switchAgent`, `switchOn` and `takeOver`, packages/runtime/
//! src/sessions/sessions.ts): as the person asks, as a lead changed is taken up, or as Althar moves one on. The new one is
//! started first, and only once it is ready is the one before stopped, so a switch that fails leaves that one working. The
//! brief is written after it stops, so it holds everything it did; and what the person said with the switch is queued then,
//! so it is the new one's first turn, after the brief, and never the old one's.

use std::collections::HashSet;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Exit, panic_said};
use althar_kit::clock::iso_of_millis;
use althar_record::Cause;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::{ActError, Lane, ReadError, content};
use futures_util::FutureExt as _;

use super::activating::Taking;
use super::calls::StartCall;
use super::connecting::{Connected, Connecting};
use super::errors::{STOPPED_STARTING, SessionError, SessionFailed, panicked_starting};
use super::handing::Handing;
use super::leading::Changing;
use super::loading::{Loading, in_live_project, not_abandoned};
use super::ports::Picking;
use super::running::{Running, StopReason, StopRequest};
use super::sending::{Message, release_held};
use super::service::Sessions;
use super::starting::{Asked, Starts, held_for_person, undo_is_prepared, undo_prepared};
use super::{Core, locked};
use crate::lead_choice::LeadChoice;
use crate::never_started::Unstarted;
use crate::stand_in::{StandIn, StandsInWhy};
use crate::state::options::{model_named, option_value};
use crate::state::thread::{Brief, Why};

/// How long a lead handed on while nearly out is away, where its window's reset isn't known.
const LOW_FOR: Duration = Duration::from_secs(60 * 60);

/// Why Althar hands a lead on, for a while: the one given the thread stands in for it until it is back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandedOn {
    /// Its usage ran out, or nearly.
    Limit,
    /// It ended a step twice without its report: the attempt it was.
    Stall { attempt_id: Option<String> },
}

impl HandedOn {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Limit => "limit",
            Self::Stall { .. } => "stall",
        }
    }
}

/// An agent asked to take a thread.
#[derive(Clone, Debug, Default)]
pub struct Switch {
    pub asked: Asked,
    /// What the person says to it with that.
    pub message: Option<Message>,
    /// The person's own switch: what was held for them goes with it, and its first turn goes on at once (ADR-037).
    pub by_person: bool,
    /// Only while this session holds the thread, by its id: nobody stopped it, nor handed the thread on, since.
    pub only_from: Option<String>,
    /// What the thread says of it; as a person's, where none is said.
    pub said: Option<String>,
    /// Why Althar hands it on; none where the lead was chosen, which leads as chosen.
    pub about: Option<HandedOn>,
}

/// Who holds a thread as another is to take it, for one that never does.
#[derive(Default)]
struct Before {
    on: Option<Arc<Running>>,
    /// Whether it was being handed over already, and what of it is, once it is being replaced.
    handing: Option<(bool, Arc<Handing>)>,
    /// What the person said with the switch, once it waits in the thread: its project's id, and its own.
    said: Option<(String, String)>,
}

/// What a session is told it takes over from, and the thread says of it.
struct From {
    on: Arc<Running>,
    model: Option<String>,
}

impl Sessions {
    /// Hands a thread to another agent, or to the same one afresh, with what the person says to it: its session's id. By work
    /// of its own, so a caller that gives up never leaves it half made.
    pub async fn switch_agent(&self, switch: Switch) -> Result<String, SessionError> {
        let (agent_id, core) = (switch.asked.agent_id.clone(), self.0.clone());
        let (call, since) = self.0.calls.asked(&switch.asked.thread_id);
        let switching = Cause::carried(async move {
            let _call = call;
            core.switch_agent(switch, since).await
        });
        let switching =
            (self.0.background).fork("Sessions.switchAgent", &self.0.closing, switching);
        match switching.join().await {
            Exit::Done(switched) => switched,
            Exit::Interrupted => Err(SessionFailed::stopped(&agent_id, STOPPED_STARTING).into()),
            Exit::Panicked(said) => Err(panicked_starting(&agent_id, &said).into()),
        }
    }
}

impl Core {
    /// Hands a thread to an agent, where its model runs, the thread saying where that isn't where it was asked for: its
    /// session's id.
    pub(super) async fn switch_agent(
        self: &Arc<Self>,
        switch: Switch,
        since: u64,
    ) -> Result<String, SessionError> {
        self.may_run.may_run(&switch.asked.thread_id).await?;
        let (asked, said) = self.routed(switch.asked.clone(), true).await?;
        let starts = Starts {
            asked,
            since,
            ..Starts::default()
        };
        let again = |starts: Starts| self.switch_locked(starts, &switch).boxed();
        let session = match again(starts.clone()).await {
            Err(SessionError::Failed(failed)) => {
                self.elsewhere_if_gone(&starts, *failed, &again).await?
            }
            other => other?,
        };
        if let Some(said) = said {
            self.say_routed(&starts.asked.thread_id, &session, &said)
                .await?;
        }
        Ok(session)
    }

    /// Switches once the thread's lock is free.
    async fn switch_locked(
        self: &Arc<Self>,
        starts: Starts,
        switch: &Switch,
    ) -> Result<String, SessionError> {
        let switching = async {
            let (mut made, mut before) = (None, Before::default());
            let switched = self.switches(&starts, switch, &mut made, &mut before);
            let switched = AssertUnwindSafe(switched.boxed()).catch_unwind().await;
            let switched = switched.unwrap_or_else(|panicked| {
                let failed = panicked_starting(&starts.asked.agent_id, &panic_said(&*panicked));
                Err(failed.into())
            });
            if let Err(error) = &switched {
                if let Some(unstarted) = made
                    && !error.is_quit()
                {
                    self.never_started.record(unstarted, error);
                }
                // Its answer gives the words back to who said them, to say again: waiting here too, they would go twice. One
                // Althar's own quitting cut short has no answer, and they wait for the next launch.
                if let Some((project_id, input_id)) = before.said.take()
                    && !error.is_quit()
                {
                    self.unsay(&project_id, &input_id).await;
                }
                self.carries_on(&starts, before).await;
            }
            switched
        };
        self.locks
            .with_lock(&starts.asked.thread_id, switching)
            .await
    }

    /// The session a switch was to replace has its thread still: it carries on as it was, with what was picked of it
    /// meanwhile. Under the thread's lock.
    async fn carries_on(self: &Arc<Self>, starts: &Starts, before: Before) {
        let Some(on) = before.on.filter(|on| self.is_on(on)) else {
            return;
        };
        // Quitting, it is stopped with all the others.
        if on.now().stopping || self.calls.are_closed() {
            return;
        }
        if self
            .calls
            .stopped_since(&starts.asked.thread_id, starts.since)
        {
            // Stopped as it switched, its stop having answered: the lead it would have handed back to stops instead.
            let by = self.calls.stopper(&starts.asked.thread_id);
            self.stop_running(&on, StopRequest::Completed(StopReason::Stopped(by)))
                .await;
            return;
        }
        let Some((was_handing, handing)) = before.handing else {
            return;
        };
        on.now().handing_over = was_handing;
        self.handed_back(&on, &handing.to, handing.picked()).await;
        on.wake.offer(());
    }

    async fn switches(
        self: &Arc<Self>,
        starts: &Starts,
        switch: &Switch,
        made: &mut Option<Unstarted>,
        before: &mut Before,
    ) -> Result<String, SessionError> {
        let asked = &starts.asked;
        let (thread_id, agent_id) = (asked.thread_id.as_str(), asked.agent_id.as_str());
        if starts.handed_on && self.calls.stopped_since(thread_id, starts.since) {
            return Err(SessionFailed::stopped(agent_id, STOPPED_STARTING).into());
        }
        before.on = self.on(thread_id);
        let on = before.on.as_ref().map(|on| &on.session_id);
        if switch.only_from.is_some() && switch.only_from.as_ref() != on {
            return Err(SessionFailed::stopped(agent_id, STOPPED_STARTING).into());
        }
        // Under way from here, as a start is: its stop calls it off, and answers without this lock.
        let call = self.calls.start(thread_id, starts.since);
        call.still_wanted(agent_id)?;
        let thread = thread_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            in_live_project(connection, &thread)?;
            let prepared = undo_is_prepared(connection, &thread)?;
            Ok::<_, ReadError>(not_abandoned(connection, &thread).map(|()| prepared))
        });
        if read.await?? {
            return Err(undo_prepared(agent_id).into());
        }
        self.runs_here(starts).await?;
        // Moved on by a limit, it reads the copies the coordinator before it did, where they still hold.
        let loading = match switch.about {
            Some(HandedOn::Limit) => Loading::Beside,
            _ => Loading::Start,
        };
        let loaded = self.load_thread(thread_id, loading).await?;
        let project_id = loaded.thread.project_id().to_owned();
        let agent = self.agents.agent(agent_id)?;
        let picking = Picking {
            agent_id: agent.id.clone(),
            project_id: project_id.clone(),
            thread_id: thread_id.to_owned(),
            account_id: asked.account_id.clone(),
            prefer_account_id: None,
            model: asked.model.clone(),
        };
        let account = self.agents.pick(picking).await?;
        let mut stands_in = None;
        let mut from = None;
        if let Some(on) = &before.on {
            let (model, effort) = self.runs_on(&on.session_id).await?;
            if let Some(about) = &switch.about {
                let was = LeadChoice {
                    agent_id: on.agent.id.clone(),
                    model: model.clone(),
                    effort,
                };
                stands_in = self.stand_in_for(on, was, asked, about).await?;
            }
            from = Some(From {
                on: on.clone(),
                model,
            });
        }
        call.still_wanted(agent_id)?;
        let to = LeadChoice {
            agent_id: agent.id.clone(),
            model: asked.model.clone(),
            effort: asked.effort.clone(),
        };
        // Starting one can take long. What is said from here is for it, while a turn of the one before may finish, and so is a
        // model or effort the person picks meanwhile.
        let was_handing = (before.on.as_ref()).is_some_and(|on| on.now().handing_over);
        let handing = self.handings.begin(thread_id, to, before.on.as_ref());
        before.handing = Some((was_handing, handing.handing()));
        let begins = Starts {
            stands_in,
            ..starts.clone()
        };
        let session_id = self.begin(&begins, &loaded, &agent.id, &account).await?;
        starts.recorded.open();
        let connecting = Connecting {
            loaded,
            session_id: session_id.clone(),
            agent,
            account,
            model: asked.model.clone(),
            effort: asked.effort.clone(),
        };
        *made = Some(connecting.unstarted());
        let connected = self.connect(&connecting, &call).await?;
        let taking = self.replaces(&connected, from.as_ref(), switch, &call, &mut before.said);
        let taking = match taking.await {
            Ok(taking) => Taking {
                handing: Some(handing),
                ..taking
            },
            Err(error) => {
                self.discard(connected, &error.to_string(), error.is_quit())
                    .await;
                return Err(error);
            }
        };
        let running = self.activate(connected, taking, call).await?;
        *made = None;
        locked(&self.retired).remove(thread_id);
        Ok(running.session_id.clone())
    }

    /// Stops the one before, now the one taking its place runs: what the thread says of it, what the person says with the
    /// switch, and what the new one takes the thread with.
    async fn replaces(
        self: &Arc<Self>,
        connected: &Connected,
        from: Option<&From>,
        switch: &Switch,
        call: &StartCall,
        said: &mut Option<(String, String)>,
    ) -> Result<Taking, SessionError> {
        let connecting = &connected.connecting;
        let agent_id = connecting.agent.id.as_str();
        let thread_id = connecting.thread().thread_id();
        let mut cut = None;
        if let Some(from) = from {
            cut = self.turn_cut(&from.on).await?;
            let superseded = StopRequest::Superseded(connecting.session_id.clone());
            self.stop_running(&from.on, superseded).await;
        }
        self.say_switched(connected, from, switch).await?;
        if let Some(message) = &switch.message {
            let project_id = connecting.thread().project_id().to_owned();
            let accepted = self.send(message.clone()).await?;
            *said = Some((project_id, accepted.input_id));
        }
        let why = Why::Takeover {
            from: from.map(|from| from.on.agent.name.clone()),
        };
        // The one before gone by now, only Althar's own switch carries on what it left: the person's is a start.
        let goes_on = if from.is_some() || switch.about.is_some() {
            let previous = from.map(|from| &from.on);
            self.left_undone(thread_id, previous, cut).await?
        } else {
            false
        };
        let written = self.brief_of(connecting.thread().clone(), why, goes_on);
        let brief = call.unless_off(agent_id, written).await?;
        let blocked = if switch.by_person {
            // The person's switch lets go of what was held for them, for the new agent; anyone else's leaves it aside.
            let by = switch.message.as_ref();
            let by = by.map_or(&self.instance.person_id, |said| &said.envelope.actor_id);
            let (thread, by) = (thread_id.to_owned(), by.clone());
            let released = self
                .ledger
                .write(None, move |writing| release_held(writing, &thread, &by));
            released.await?;
            None
        } else {
            let thread = thread_id.to_owned();
            let held = self.reads.run(Lane::Interactive, move |connection| {
                held_for_person(connection, &thread)
            });
            let held: HashSet<String> = held.await?.into_iter().collect();
            let before = from.and_then(|from| from.on.now().blocked.clone());
            match (before, held.is_empty()) {
                (before, true) => before,
                (before, false) => Some(&before.unwrap_or_default() | &held),
            }
        };
        Ok(Taking {
            brief: Brief {
                closing: "Carry on with the task from where it stands.".to_owned(),
                by_person: switch.by_person,
                ..Brief::from(brief)
            },
            blocked,
            ..Taking::default()
        })
    }

    async fn say_switched(
        &self,
        connected: &Connected,
        from: Option<&From>,
        switch: &Switch,
    ) -> Result<(), ActError> {
        let connecting = &connected.connecting;
        let agent = &connecting.agent;
        let same = from.filter(|from| from.on.agent.id == agent.id);
        let title = match (&switch.said, from, same) {
            (Some(said), ..) => said.clone(),
            (None, None, _) => format!("{} takes over.", agent.name),
            (None, Some(from), None) => {
                format!("Switched from {} to {}.", from.on.agent.name, agent.name)
            }
            // The same agent again says what changed: its model, or nothing but a fresh session.
            (None, _, Some(from)) => {
                let options = connected.session.options();
                let to = option_value(&options, Some(&agent.options.model));
                match (from.model.as_deref(), to) {
                    (Some(was), Some(to)) if was != to => format!(
                        "Switched from {} to {}.",
                        model_named(agent, &options, was),
                        model_named(agent, &options, to)
                    ),
                    _ => format!("Started {} afresh.", agent.name),
                }
            }
        };
        // Another model takes the thread, not the same one on another of its accounts: always shown, whatever made the
        // switch, never a silent one.
        let model = connecting.model.as_ref();
        let moved = same.is_none_or(|from| model.is_some() && model != from.model.as_ref());
        let about = switch.about.as_ref();
        let said = content! { Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => title,
            "about" if about.map(HandedOn::as_str),
            "handover" if (about.is_some() && moved).then_some(true),
        };
        let thread = connecting.thread();
        let at = At {
            session_id: Some(connecting.session_id.clone()),
            ..At::of(thread.project_id(), thread.thread_id())
        };
        self.runs_on_from_here(connected).await?;
        self.ledger
            .write(None, move |writing| add_item(writing, &at, &said).map(drop))
            .await
    }

    /// Who a session Althar hands the thread to stands in for: the lead the one before stood in for, where it did, on the same
    /// terms; else the one before itself, as it ran, until its reset or the end of the step it failed. None where it is the
    /// same lead again, started afresh or on another of its accounts, or the one it stood in for taking the thread back.
    async fn stand_in_for(
        &self,
        on: &Running,
        was: LeadChoice,
        to: &Asked,
        about: &HandedOn,
    ) -> Result<Option<StandIn>, ActError> {
        let kept = self.stands_in(&on.session_id).await?;
        let stood_in = kept.is_some();
        let given = kept.unwrap_or_else(|| StandIn {
            agent_id: was.agent_id,
            model: was.model,
            effort: was.effort,
            account_id: Some(on.account.id.clone()),
            until: None,
            why: None,
            attempt_id: None,
        });
        if given.agent_id == to.agent_id && (to.model.is_none() || to.model == given.model) {
            return Ok(None);
        }
        if stood_in {
            return Ok(Some(given));
        }
        if let HandedOn::Stall { attempt_id } = about {
            return Ok(Some(StandIn {
                why: Some(StandsInWhy::Stall),
                attempt_id: attempt_id.clone(),
                ..given
            }));
        }
        if let Some(until) = self.agents.out_until(&on.account).await? {
            return Ok(Some(StandIn {
                until: Some(until),
                ..given
            }));
        }
        // Handed on while only nearly out, it isn't out at all: it is back once its window resets, not at once.
        let low = self.agents.nearly_out(&given, on.project_id()).await?;
        let away = i64::try_from(LOW_FOR.as_millis()).unwrap_or(i64::MAX);
        let until = low.unwrap_or_else(|| iso_of_millis(self.now() + away));
        Ok(Some(StandIn {
            until: Some(until),
            why: Some(StandsInWhy::Low),
            ..given
        }))
    }

    /// Another agent takes a lead over between turns, as it was changed, by work of its own: with what waits for the lead. One
    /// that can't start leaves the lead as it is, said.
    pub(super) fn takes_over(self: &Arc<Self>, on: &Arc<Running>, next: LeadChoice) {
        let (call, since) = self.calls.asked(on.thread_id());
        let (core, on) = (self.clone(), on.clone());
        let taking = async move {
            let _call = call;
            if let Err(error) = core.take_over(&on, next, since).await {
                tracing::warn!(%error, "Could not hand a lead to the agent it was changed to");
                core.lead_stays(&on, since).await;
            }
        };
        self.background
            .fork("Sessions.takeOver", &self.closing, taking);
    }

    async fn take_over(
        self: &Arc<Self>,
        on: &Arc<Running>,
        next: LeadChoice,
        since: u64,
    ) -> Result<(), SessionError> {
        // The lead a stand-in stood in for, taking the thread back as Althar queued it: said now it does.
        let standing = self
            .stands_in(&on.session_id)
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "Could not read who a session stands in for");
                None
            });
        let back = standing.filter(|given| {
            given.agent_id == next.agent_id && (next.model.is_none() || next.model == given.model)
        });
        let (said, about) = match &back {
            None => (None, None),
            Some(given) => {
                let about = match given.why {
                    Some(StandsInWhy::Stall) => HandedOn::Stall { attempt_id: None },
                    _ => HandedOn::Limit,
                };
                (Some(self.back_said(given, on).await), Some(about))
            }
        };
        let switch = Switch {
            asked: Asked {
                thread_id: on.thread_id().to_owned(),
                agent_id: next.agent_id,
                model: next.model,
                effort: next.effort,
                account_id: None,
            },
            said,
            about,
            ..Switch::default()
        };
        self.switch_agent(switch, since).await.map(drop)
    }

    async fn lead_stays(self: &Arc<Self>, on: &Arc<Running>, since: u64) {
        // Stopped, or replaced, or let go of as Althar quits: nothing carries on to say.
        if !self.is_on(on) || self.calls.stopped_since(on.thread_id(), since) {
            return;
        }
        on.now().handing_over = false;
        let how = Changing {
            only_if_none: true,
            resolved: true,
            ..Changing::default()
        };
        if let Err(error) = self.change_lead(on, None, how).await {
            tracing::warn!(%error, "Could not say who leads a session that carries on");
        }
        let title = format!(
            "{} carries on: the agent it was changed to couldn’t start.",
            on.agent.name
        );
        let said = content! { Notice;
            "source" => "runtime", "severity" => "warning", "title" => title,
        };
        if let Err(error) = self.say_of(on, &on.session_id, said).await {
            tracing::warn!(%error, "Could not say a lead stayed as it was");
        }
        self.applies_lead(on);
        on.wake.offer(());
    }
}
