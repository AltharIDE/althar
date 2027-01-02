//! Who leads a thread next, where the person or Althar changes that while a session holds it (`chooseLead`, `changeLead`, `setLeadChoice`,
//! `applyLead` and `giveBack`, packages/runtime/src/sessions/sessions.ts): kept as a fact of its session's, and
//! taken up between turns. The same agent on another model or effort is set at once where nothing runs; another agent takes
//! the thread over as what is said next is delivered (`delivering`).

use std::sync::{Arc, Mutex};

use althar_kit::errors::ErrorCode;
use althar_record::{Cause, Writing, fields, set};
use althar_rt_place::agents::accounts::limits::Choice;
use althar_rt_place::workers::choice::WorkerChoice;
use althar_rt_store::cards::touch_task;
use althar_rt_store::items::add_item;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, content};

use super::keeping::state_of;
use super::ports::{AgentsHere, Route, Routing};
use super::running::Running;
use super::service::Sessions;
use super::{Core, locked};
use crate::goals::runnable_goal;
use crate::lead_choice::LeadChoice;
use crate::stand_in::{StandIn, StandsInWhy, stand_in_of, when_back};
use crate::team_lead::HeldLead;

/// A lead picked for a thread: what it doesn't name stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    pub thread_id: String,
    pub agent_id: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// When a lead picked leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leads {
    /// It does already.
    Now,
    /// From the thread's next turn.
    Next,
}

/// What the worker a thread's lead runs on can start, for a lead picked there; any, where it runs on this computer.
pub(super) struct Starting {
    worker: Option<WorkerChoice>,
    agents: Arc<dyn AgentsHere>,
}

impl Starting {
    /// Refuses a lead its worker can't start (`checkLeadPick`, packages/runtime/src/sessions/threadPlace.ts).
    pub fn check(&self, picked: &LeadChoice) -> Result<(), ActError> {
        let choice = Choice {
            agent_id: &picked.agent_id,
            model: picked.model.as_deref(),
        };
        let Some(why) = self.worker.as_ref().and_then(|one| one.refuses(choice)) else {
            return Ok(());
        };
        let agent = self.agents.agent(&picked.agent_id);
        let name = agent.map_or_else(|_| picked.agent_id.clone(), |agent| agent.name.clone());
        Err(ReadError::Refused {
            by: "ModelUnchanged",
            words: format!("{name}’s model didn't change. {why}"),
        }
        .into())
    }
}

/// How who leads next is changed.
#[derive(Clone, Debug, Default)]
pub(super) struct Changing {
    /// Only while this one is to.
    pub after: Option<LeadChoice>,
    /// Only while none is to.
    pub only_if_none: bool,
    /// Only while its goal is this one, by its number.
    pub goal: Option<i64>,
    /// What was chosen, which ends a stand-in's standing in.
    pub choice: Option<LeadChoice>,
    /// The agent took the lead chosen, or refused it. Taken away for a takeover, it is neither yet.
    pub resolved: bool,
}

/// What an account's lead standing in for another is told by, as it is one still.
fn about(given: &StandIn) -> &'static str {
    match given.why {
        Some(StandsInWhy::Stall) => "stall",
        _ => "limit",
    }
}

impl Sessions {
    /// Picks who leads a thread from its next turn, as its session holds it: taken at once, and set on the agent, or handed to
    /// another, between turns. By work of its own, so a caller that gives up never leaves a pick half taken.
    pub async fn choose_lead(&self, pick: Pick) -> Result<Leads, ActError> {
        let core = self.0.clone();
        let choosing = Cause::carried(async move { core.choose_lead(pick).await });
        let choosing = (self.0.background).fork("Sessions.chooseLead", &self.0.closing, choosing);
        let closed = || Err(ErrorCode::NoSession.into());
        choosing.join().await.done().unwrap_or_else(closed)
    }

    /// Has this lead a thread from its next turn, instead of any picked before: when it does, or none where no session is on
    /// the thread, or its session is on its way out. Nothing is set on the agent meanwhile.
    pub async fn lead_by(
        &self,
        thread_id: &str,
        lead: LeadChoice,
    ) -> Result<Option<Leads>, ActError> {
        let Some(running) = self.0.on(thread_id) else {
            return Ok(None);
        };
        let core = self.0.clone();
        let changing = Cause::carried(async move {
            let changed = core.changing_lead(&running, move |core, writing, running| {
                core.led_by(writing, running, lead)
            });
            changed.await
        });
        let changing = (self.0.background).fork("Sessions.leadBy", &self.0.closing, changing);
        changing.join().await.done().unwrap_or(Ok(None))
    }

    /// The session on a thread, with who is to lead it next, for who leads its task ([`crate::team_lead::team_leads_of`]).
    pub fn held_lead(&self, thread_id: &str) -> Option<HeldLead> {
        self.0.held_lead(thread_id)
    }

    /// Has the lead a session stands in for take its thread back from its next turn: whether it does.
    pub async fn give_back(&self, thread_id: &str, session_id: &str) -> Result<bool, ActError> {
        self.0.give_back(thread_id, session_id).await
    }

    /// Who a session stands in for, while it does.
    pub async fn stands_in(&self, session_id: &str) -> Result<Option<StandIn>, ActError> {
        self.0.stands_in(session_id).await
    }

    /// When the lead a session stands in for can take its thread back, in milliseconds (0: now): none where that can't be
    /// told yet, or it stands in for no one, or is to hand its thread on already.
    pub async fn back_at(
        &self,
        thread_id: &str,
        session_id: &str,
    ) -> Result<Option<i64>, ActError> {
        let core = &self.0;
        let running = core.on(thread_id).filter(|on| on.session_id == session_id);
        let Some(running) = running.filter(|on| {
            let now = on.now();
            !now.stopping && !now.handing_over && now.moves.next_lead.is_none()
        }) else {
            return Ok(None);
        };
        let Some(given) = core.stands_in(session_id).await? else {
            return Ok(None);
        };
        let out = core.agents.spent(&given, running.project_id()).await?;
        let read = core.reads.run(Lane::Background, move |connection| {
            when_back(connection, &given, |_| Ok(out))
        });
        Ok(read.await?)
    }
}

impl Core {
    pub(super) fn held_lead(&self, thread_id: &str) -> Option<HeldLead> {
        let running = self.on(thread_id)?;
        let next_lead = running.now().moves.next_lead.clone();
        Some(HeldLead {
            session_id: running.session_id.clone(),
            next_lead,
        })
    }

    /// Whether a session holds its thread.
    pub(super) fn is_on(&self, running: &Arc<Running>) -> bool {
        (self.on(running.thread_id())).is_some_and(|on| Arc::ptr_eq(&on, running))
    }

    /// Changes who leads next, in the transaction it is part of: what is kept has a revision of its own, and says nothing of
    /// what the agent took. False where it no longer holds, or the session is on its way out.
    fn lead_changes(
        &self,
        writing: &Writing<'_>,
        running: &Arc<Running>,
        next: Option<LeadChoice>,
        how: &Changing,
    ) -> Result<bool, ActError> {
        let is_on = self.is_on(running);
        {
            let now = running.now();
            let stands = now.moves.next_lead.as_ref();
            let after = how.after.as_ref();
            if !is_on
                || now.stopping
                || after.is_some_and(|after| stands != Some(after))
                || (how.only_if_none && stands.is_some())
            {
                return Ok(false);
            }
            if how.choice.is_none() && !how.resolved && stands == next.as_ref() {
                return Ok(true);
            }
        }
        if let Some(revision) = how.goal {
            let thread_id = running.thread_id();
            let goal = writing
                .read(|connection| runnable_goal(connection, thread_id).map_err(ActError::from))?;
            if goal.is_none_or(|goal| goal.revision != revision) {
                return Ok(false);
            }
        }
        let id = running.session_id.as_str();
        let Some(state) = state_of(writing, id)? else {
            return Err(ErrorCode::NoSession.into());
        };
        let revision = writing.change(id, &set!("provider_sessions"; "state" => state))?;
        let payload = fields! {
            "nextLead" => next.as_ref().map(LeadChoice::next_said),
            "choice" if how.choice.as_ref().map(LeadChoice::choice_said),
            "resolved" if how.resolved.then_some(true),
        };
        let kind = "provider_session.lead_choice_changed";
        self.keeper
            .session_fact(writing, running.project_id(), id, revision, kind, payload)?;
        if let Some(task_id) = running.thread.task_id() {
            touch_task(writing, task_id)?;
        }
        running.now().moves.next_lead = next;
        Ok(true)
    }

    /// One transaction that may change who leads next: where it isn't kept, the lead is as it was.
    async fn changing_lead<T: Send + 'static>(
        self: &Arc<Self>,
        running: &Arc<Running>,
        work: impl FnOnce(&Self, &Writing<'_>, &Arc<Running>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, ActError> {
        let changed: Arc<Mutex<Option<[Option<LeadChoice>; 2]>>> = Arc::default();
        let (core, of, keeping) = (self.clone(), running.clone(), changed.clone());
        let kept = self.ledger.write(None, move |writing| {
            let was = of.now().moves.next_lead.clone();
            let done = work(&core, writing, &of);
            *locked(&keeping) = Some([was, of.now().moves.next_lead.clone()]);
            done
        });
        let kept = kept.await;
        if kept.is_err()
            && let Some([was, changed]) = locked(&changed).take()
        {
            let mut now = running.now();
            if now.moves.next_lead == changed {
                now.moves.next_lead = was;
            }
        }
        kept
    }

    /// Changes who leads next: whether it did.
    pub(super) async fn change_lead(
        self: &Arc<Self>,
        running: &Arc<Running>,
        next: Option<LeadChoice>,
        how: Changing,
    ) -> Result<bool, ActError> {
        self.changing_lead(running, move |core, writing, running| {
            core.lead_changes(writing, running, next, &how)
        })
        .await
    }

    /// The person's pick of who leads a thread from its next turn. While a fresh session takes it over, the pick is that one's,
    /// until it holds it.
    pub(super) async fn choose_lead(self: &Arc<Self>, pick: Pick) -> Result<Leads, ActError> {
        let thread_id = pick.thread_id.as_str();
        let starts = Arc::new(Starting {
            worker: self.lead_worker(thread_id).await?,
            agents: self.agents.clone(),
        });
        loop {
            if let Some((picked, from)) = self.handings.pick(&pick, &starts)? {
                if let Some(from) = from {
                    self.show_picked(&from, picked).await;
                }
                return Ok(Leads::Next);
            }
            let Some(running) = self.on(thread_id) else {
                return Err(ErrorCode::NoSession.into());
            };
            let (asked, starts) = (pick.clone(), starts.clone());
            let chosen = self.changing_lead(&running, move |core, writing, running| {
                core.chosen(writing, running, (asked, &starts))
            });
            if let Some(leads) = chosen.await? {
                self.applies_lead(&running);
                return Ok(leads);
            }
            // Another took the thread as this waited, or takes it now: the pick is that one's.
            if self.is_on(&running) && !self.handings.is_on(thread_id) {
                return Err(ErrorCode::NoSession.into());
            }
        }
    }

    /// Shows a lead picked for the session taking a thread over on the one going out, while it holds the thread.
    async fn show_picked(self: &Arc<Self>, from: &Arc<Running>, picked: LeadChoice) {
        let how = Changing {
            choice: Some(picked.clone()),
            ..Changing::default()
        };
        if let Err(error) = self.change_lead(from, Some(picked), how).await {
            tracing::warn!(%error, "Could not say a lead picked while a session takes over");
        }
    }

    /// Keeps a lead as the one that leads next, whole: what it doesn't name is as the session runs now.
    fn led_by(
        &self,
        writing: &Writing<'_>,
        running: &Arc<Running>,
        lead: LeadChoice,
    ) -> Result<Option<Leads>, ActError> {
        let (on_model, on_effort) = runs_on_now(writing, &running.session_id)?;
        let own = running.agent.id == lead.agent_id;
        let as_it_is = |named: &Option<String>, on: &Option<String>| named.is_none() || named == on;
        let same = own && as_it_is(&lead.model, &on_model) && as_it_is(&lead.effort, &on_effort);
        let on = |on: Option<String>| on.filter(|_| own);
        let choice = LeadChoice {
            agent_id: lead.agent_id.clone(),
            model: lead.model.clone().or_else(|| on(on_model)),
            effort: lead.effort.clone().or_else(|| on(on_effort)),
        };
        let how = Changing {
            choice: Some(choice),
            ..Changing::default()
        };
        let next = (!same).then_some(lead);
        let leads = if same { Leads::Now } else { Leads::Next };
        let is_kept = self.lead_changes(writing, running, next, &how)?;
        Ok(is_kept.then_some(leads))
    }

    /// Keeps a pick on the session holding the thread; none where it no longer does.
    fn chosen(
        &self,
        writing: &Writing<'_>,
        running: &Arc<Running>,
        (pick, starts): (Pick, &Starting),
    ) -> Result<Option<Leads>, ActError> {
        let (on_model, on_effort) = runs_on_now(writing, &running.session_id)?;
        // Of the agent it is on, unless the pick named another: that one takes over as what is said next is delivered.
        let own_id = running.agent.id.as_str();
        let agent_id = pick.agent_id.unwrap_or_else(|| own_id.to_owned());
        let own = agent_id == own_id;
        // What was chosen before and isn't set yet stands, but for what is chosen now.
        let (before, setting) = {
            let now = running.now();
            let before = now.moves.next_lead.clone();
            (
                before.filter(|before| before.agent_id == agent_id),
                now.setting_lead,
            )
        };
        let (model, effort) = before.map_or((None, None), |before| (before.model, before.effort));
        let picked = LeadChoice {
            agent_id,
            model: pick.model.or(model),
            effort: pick.effort.or(effort),
        };
        if !own || picked.model.is_some() {
            starts.check(&picked)?;
        }
        let as_it_is =
            |picked: &Option<String>, on: &Option<String>| picked.is_none() || picked == on;
        let same =
            own && as_it_is(&picked.model, &on_model) && as_it_is(&picked.effort, &on_effort);
        // Back on what it is on, with nothing being set, nothing is left to take up. While one is being set it is kept, so it
        // is set back after.
        let next = (!same || setting).then(|| picked.clone());
        let on = |on: Option<String>| on.filter(|_| own);
        let choice = LeadChoice {
            agent_id: picked.agent_id.clone(),
            model: picked.model.clone().or_else(|| on(on_model)),
            effort: picked.effort.clone().or_else(|| on(on_effort)),
        };
        let how = Changing {
            choice: Some(choice),
            ..Changing::default()
        };
        if !self.lead_changes(writing, running, next, &how)? {
            return Ok(None);
        }
        self.handings.keep(running.thread_id(), picked);
        Ok(Some(if same { Leads::Now } else { Leads::Next }))
    }

    /// What the session that took the thread was given as its lead, said on it.
    pub(super) async fn adopted(self: &Arc<Self>, running: &Arc<Running>, pick: LeadChoice) {
        let how = Changing {
            after: Some(pick.clone()),
            choice: Some(pick.clone()),
            ..Changing::default()
        };
        if let Err(error) = self.change_lead(running, Some(pick), how).await {
            tracing::warn!(%error, "Could not say the lead a new session took up");
        }
    }

    /// A fresh session that never took the thread leaves it to the one that has it: a pick of another agent than the one that
    /// didn't start stays its next lead, one of its own set between turns; one of the agent that didn't start goes with it.
    pub(super) async fn handed_back(
        self: &Arc<Self>,
        running: &Arc<Running>,
        to: &LeadChoice,
        pick: Option<LeadChoice>,
    ) {
        let Some(pick) = pick else {
            self.applies_lead(running);
            return;
        };
        let went = pick.agent_id == to.agent_id && pick.agent_id != running.agent.id;
        let changed = if went {
            let how = Changing {
                after: Some(pick),
                resolved: true,
                ..Changing::default()
            };
            self.change_lead(running, None, how).await
        } else {
            // Shown on it already as it was picked; picked again since, that one stands.
            let how = Changing {
                only_if_none: true,
                choice: Some(pick.clone()),
                ..Changing::default()
            };
            self.change_lead(running, Some(pick), how).await
        };
        if let Err(error) = changed {
            tracing::warn!(%error, "Could not say who leads a session that carries on");
        }
        self.applies_lead(running);
    }

    /// Who is to lead a session next, where that is its own agent on another model or effort.
    pub(super) fn own_next(running: &Running) -> Option<LeadChoice> {
        let next = running.now().moves.next_lead.clone();
        next.filter(|next| next.agent_id == running.agent.id)
    }

    /// Sets on the session's own agent what was chosen of its model or effort, where nothing runs, by work of its own. A turn
    /// at work waits: it is set as the turn is over, or as what is said next is delivered.
    pub(super) fn applies_lead(self: &Arc<Self>, running: &Arc<Running>) {
        if Self::own_next(running).is_none() {
            return;
        }
        let (core, of) = (self.clone(), running.clone());
        let applying = async move {
            if let Err(error) = core.apply_lead(&of).await {
                tracing::warn!(%error, "Could not set the lead as chosen");
            }
        };
        self.background
            .fork("Sessions.applyLead", &running.scope, applying);
    }

    async fn apply_lead(self: &Arc<Self>, running: &Arc<Running>) -> Result<(), ActError> {
        // Read under the lock, as what was chosen last: a turn that began, or was being delivered, while this waited has it.
        let _setting = running.lead_lock.lock().await;
        loop {
            let is_on = self.is_on(running);
            let busy = {
                // Being handed to another session, what was chosen is that one's, never set on this one on its way out.
                let now = running.now();
                now.turn.is_some() || now.lead_held || now.stopping || now.handing_over
            };
            let Some(next) = Self::own_next(running).filter(|_| is_on && !busy) else {
                return Ok(());
            };
            if self.takes_up(running, next).await? {
                return Ok(());
            }
        }
    }

    /// Sets the lead chosen as a turn is made ready, and again whatever is chosen while it is being set: the turn begins on
    /// the last choice.
    pub(super) async fn set_own_lead(
        self: &Arc<Self>,
        running: &Arc<Running>,
    ) -> Result<(), ActError> {
        let _setting = running.lead_lock.lock().await;
        while let Some(next) = Self::own_next(running) {
            let stopping = running.now().stopping;
            if stopping || !self.is_on(running) || self.takes_up(running, next).await? {
                break;
            }
        }
        Ok(())
    }

    /// Sets it: taken up once set, or refused, as until then the thread says it leads from here. False where another was chosen
    /// meanwhile.
    async fn takes_up(
        self: &Arc<Self>,
        running: &Arc<Running>,
        next: LeadChoice,
    ) -> Result<bool, ActError> {
        self.settle_lead(running, &next).await;
        let how = Changing {
            after: Some(next),
            resolved: true,
            ..Changing::default()
        };
        self.change_lead(running, None, how).await
    }

    /// The lead a session stands in for is back: it leads the thread again from its next turn, and the thread says so as it
    /// does. False where it can't be queued back now. Until it leads, the stand-in stays one, so a stop, a restart or a lead
    /// that couldn't start tries again.
    pub(super) async fn give_back(
        self: &Arc<Self>,
        thread_id: &str,
        session_id: &str,
    ) -> Result<bool, ActError> {
        let Some(running) = self.on(thread_id) else {
            return Ok(false);
        };
        let Some(asked) = self.stands_in(session_id).await? else {
            return Ok(false);
        };
        // The lead given turned off since, as a whole: the stand-in carries on, rather than hand the thread to a third.
        if self.agents.is_off(&asked.agent_id).await? {
            return Ok(false);
        }
        // Its model turned off on the stand-in's own agent, the given lead comes back as that model through another agent with
        // room, as any session started on it would; none has it, the stand-in carries on.
        let mut through = None;
        if asked.agent_id == running.agent.id && asked.model.is_some() {
            let routing = Routing {
                agent_id: asked.agent_id.clone(),
                model: asked.model.clone(),
                project_id: running.project_id().to_owned(),
                reviewing: None,
                worker: None,
            };
            match self.agents.route(routing).await? {
                Route::Here => {}
                Route::Onward { to, said } if to.agent_id != asked.agent_id && !to.off => {
                    through = Some((to, said));
                }
                Route::Onward { .. } | Route::Refused(_) => return Ok(false),
            }
        }
        // One transaction: the stand-in still the lead, still standing in, and nothing chosen for it since, as the lead given
        // back is queued; a choice made meanwhile is never written over. No choice is recorded, so the stand-in stays one.
        let same = self.agents.same_model().await?;
        let (session, given) = (session_id.to_owned(), asked.clone());
        let to = through.as_ref().map(|(to, _)| to.clone());
        let queued = self.changing_lead(&running, move |core, writing, running| {
            if running.session_id != session || running.now().handing_over {
                return Ok(false);
            }
            let standing =
                writing.read(|connection| Ok::<_, ActError>(stand_in_of(connection, &session)?))?;
            let standing = standing.and_then(|standing| standing.read(&same));
            let still =
                standing.filter(|one| one.agent_id == given.agent_id && one.model == given.model);
            let Some(still) = still else {
                return Ok(false);
            };
            // The effort it was given goes with it either way, as a session's does where its work goes on elsewhere.
            let (agent_id, model) = match to {
                Some(to) => (to.agent_id, to.model),
                None => (still.agent_id, still.model),
            };
            let next = LeadChoice {
                agent_id,
                model,
                effort: still.effort,
            };
            let how = Changing {
                only_if_none: true,
                ..Changing::default()
            };
            core.lead_changes(writing, running, Some(next), &how)
        });
        if !queued.await? {
            return Ok(false);
        }
        if let Some((_, said)) = through {
            // Handed to another agent between turns: said here, as that agent isn't the one it stood in for.
            self.say_handed(&running, "info", said, Some(about(&asked)))
                .await?;
        } else if asked.agent_id == running.agent.id {
            // The same agent on its own model again is set between turns, with no hand-over to say it: said here.
            let said = self.back_said(&asked, &running).await;
            self.say_handed(&running, "info", said, Some(about(&asked)))
                .await?;
            self.applies_lead(&running);
        }
        Ok(true)
    }

    /// What the thread says as the lead a session stood in for takes it back from it.
    pub(super) async fn back_said(&self, given: &StandIn, stood_in: &Running) -> String {
        let model = self.runs_on(&stood_in.session_id).await.unwrap_or_default();
        let stand_in = LeadChoice {
            agent_id: stood_in.agent.id.clone(),
            model: model.0,
            effort: None,
        };
        let account = Some(stood_in.account.id.as_str());
        self.agents.back_words(given, &stand_in, account).await
    }

    /// Says where a thread's lead goes, which the window always shows.
    pub(super) async fn say_handed(
        &self,
        running: &Running,
        severity: &'static str,
        title: String,
        about: Option<&'static str>,
    ) -> Result<(), ActError> {
        let said = content! { Notice;
            "source" => "runtime",
            "severity" => severity,
            "title" => title,
            "about" if about,
            "handover" => true,
        };
        let mut at = running.at(None);
        // A lead given back is the thread's word, not the stand-in's session's.
        at.session_id = at.session_id.filter(|_| about.is_none());
        self.ledger
            .write(None, move |writing| add_item(writing, &at, &said).map(drop))
            .await
    }
}

/// What a session runs on, in a transaction.
fn runs_on_now(
    writing: &Writing<'_>,
    session_id: &str,
) -> Result<(Option<String>, Option<String>), ActError> {
    writing.read(|connection| {
        let on = "SELECT model, effort FROM provider_sessions WHERE id = ?1";
        let on = first(connection, on, [session_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        Ok(on.unwrap_or_default())
    })
}
