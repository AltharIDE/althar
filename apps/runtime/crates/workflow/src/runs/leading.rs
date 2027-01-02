//! The task's lead on its step (`leadOn`, `startFirst` and `startPlaced`, packages/runtime/src/workflow/runs/runs.ts): the one
//! running, moved to the model or the account the step asks for, or the plan's started, or whoever stands in for it.

use std::sync::Arc;

use althar_domain::{AggregateType, NodeAttemptState};
use althar_kit::clock::iso_of_millis;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{fields, set};
use althar_rt_place::agents::accounts::limits::Choice;
use althar_rt_read::standing::line::queue::{Waiter, Waits};
use althar_rt_sessions::sessions::Asked;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::switching::{HandedOn, Switch};
use althar_rt_sessions::stand_in::{StandIn, StandsInWhy};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;

use super::admission::Attempt;
use super::after_stop::{RESUME, lead_kept};
use super::capacity::{About, OnStep, UNKNOWN_RESET, last_on, out_said};
use super::kept_answers::KeptAnswer;
use super::placing::Placing;
use super::record::{Planned, Run, current_run};
use super::resuming::{Failing, Resuming};
use super::reviewing::open_findings;
use super::service::{Inner, Runs};
use super::steps::Started;
use super::stuck_info::{On, StepKind, StuckInfo};
use super::turnstile::Turn;
use super::waiting::{Waiting, picked_in, waited_since};
use super::watching::Called;
use crate::busy::{Hold, Starts};

/// The agent that leads where a plan names none, as one written before any was chosen.
pub(super) const DEFAULT_LEAD: &str = "claude-code";

/// Another lead than the plan's, for a step handed on.
#[derive(Clone, Debug, Default)]
pub(super) struct Onto {
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub account_id: Option<String>,
    /// What the thread says of it, and what Althar deals with by it.
    pub said: Option<(String, HandedOn)>,
}

/// What a thread's last session was on, by its id.
fn last_session(
    connection: &Connection,
    thread: &str,
) -> Result<Option<(String, Planned)>, ReadError> {
    let last = "SELECT id FROM provider_sessions WHERE thread_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT 1";
    let id: Option<String> = first(connection, last, [thread], |row| row.get(0))?;
    Ok(id.zip(last_on(connection, thread)?))
}

/// What a session runs on.
pub(super) fn session_on(
    connection: &Connection,
    session: &str,
) -> Result<Option<Planned>, ReadError> {
    first(
        connection,
        "SELECT agent_id, model, effort FROM provider_sessions WHERE id = ?1",
        [session],
        |row| {
            Ok(Planned {
                agent_id: row.get(0)?,
                model: row.get(1)?,
                effort: row.get(2)?,
            })
        },
    )
}

fn about_of(about: &HandedOn) -> About {
    match about {
        HandedOn::Limit => About::Limit,
        HandedOn::Stall { .. } => About::Stall,
    }
}

impl Inner {
    /// The model a session is on, where it says.
    pub async fn model_of(&self, session_id: &str) -> Result<Option<String>, ActError> {
        let session = session_id.to_owned();
        let on = self
            .read(move |connection| session_on(connection, &session))
            .await?;
        Ok(on.and_then(|on| on.model))
    }

    /// Whether a session kept for a step is on the model the step asks for, put there where it was on another of its agent's.
    /// One the agent won't move isn't kept: the step starts afresh on its model instead.
    pub async fn on_model(
        &self,
        thread_id: &str,
        session_id: &str,
        model: Option<&str>,
    ) -> Result<bool, ActError> {
        let Some(model) = model else {
            return Ok(true);
        };
        if self.model_of(session_id).await?.as_deref() == Some(model) {
            return Ok(true);
        }
        if !self.sessions.set_model(thread_id, model).await {
            return Ok(false);
        }
        // Moved, it is on what the agent says it took, which may not be what was asked for.
        Ok(self.model_of(session_id).await?.as_deref() == Some(model))
    }

    /// The lead's session for a step: the one running, or the plan's lead started, or, with `onto`, the one it is handed to.
    /// One on an account that is out of usage hands over, to the same agent's next account where it has one (ADR-012); so does
    /// one on an agent the person turned off since, to where its work goes now.
    pub async fn lead_on(&self, run: &Run, onto: Option<Onto>) -> Result<String, SessionError> {
        let implement = run.steps().map_err(ActError::from)?.implement;
        let limits = self.limits();
        let wanted = match (&onto, &implement) {
            (Some(onto), _) => onto.agent_id.clone(),
            (None, Some(plan)) => plan.agent_id.clone(),
            (None, None) => DEFAULT_LEAD.to_owned(),
        };
        // One being stopped isn't carried on with: a new one starts once it has gone.
        let live = self.sessions.on(&run.thread);
        let Some(live) = live.filter(|live| !live.summary().stopping) else {
            return self.lead_starts(run, implement, &wanted, onto).await;
        };
        let (agent_id, account_id) = (live.agent.id.as_str(), live.account.id.as_str());
        let spent =
            limits.out_account(account_id).await?.is_some() || limits.agent_off(agent_id).await?;
        // Auto weighs a lead kept on its step's model too, not only one starting afresh: the plan's usage may cross over while
        // it runs.
        let plans = implement.as_ref().filter(|_| onto.is_none() && !spent);
        let planned = plans.and_then(|plan| plan.model.as_deref());
        let moved = match planned {
            Some(model) if self.model_of(&live.session_id).await?.as_deref() == Some(model) => {
                self.lighter_model(run, agent_id, Some(model)).await
            }
            _ => None,
        };
        let asked = onto.as_ref();
        let next_account = (asked.and_then(|onto| onto.account_id.clone()))
            .or_else(|| moved.as_ref().map(|moved| moved.account_id.clone()));
        let next_model = (moved.as_ref().map(|moved| moved.model.clone()))
            .or_else(|| asked.and_then(|onto| onto.model.clone()));
        let stays = !spent
            && asked.is_none_or(|onto| onto.agent_id == agent_id)
            && next_account
                .as_deref()
                .is_none_or(|next| next == account_id);
        if stays {
            // Kept, it moves to a model asked for now, or the lighter one Auto picked; the plan's, or one the person set on it
            // since, stays. One that won't move starts afresh.
            let model = next_model.as_deref();
            if (self.on_model(&run.thread, &live.session_id, model)).await? {
                return Ok(live.session_id.clone());
            }
            let afresh = Asked {
                thread_id: run.thread.clone(),
                agent_id: agent_id.to_owned(),
                model: next_model,
                ..Asked::default()
            };
            self.stops(&run.thread).await;
            let started = self.sessions.start(afresh).await;
            return started.map_err(|not| not.error);
        }
        // Moving the same model to another account also keeps the person's effort choice.
        let effort = match asked.and_then(|onto| onto.effort.clone()) {
            Some(effort) => Some(effort),
            None if moved.is_some() => {
                let session = live.session_id.clone();
                let on = self.read(move |connection| session_on(connection, &session));
                on.await?.and_then(|on| on.effort)
            }
            None => None,
        };
        let said = onto.and_then(|onto| onto.said);
        let (said, about) = said.unzip();
        let switch = Switch {
            asked: Asked {
                thread_id: run.thread.clone(),
                agent_id: wanted,
                model: next_model,
                effort,
                account_id: next_account,
            },
            said,
            about,
            ..Switch::default()
        };
        self.sessions.switch_agent(switch).await
    }

    /// No lead runs: the plan's starts, or, out of usage where the project moves on, the next free agent instead; or the one
    /// the step is handed to.
    async fn lead_starts(
        &self,
        run: &Run,
        implement: Option<Planned>,
        wanted: &str,
        onto: Option<Onto>,
    ) -> Result<String, SessionError> {
        let instead = match &implement {
            Some(plan) if onto.is_none() => {
                (self.instead_of(run, plan, StepKind::Implement, (false, &[]))).await?
            }
            _ => None,
        };
        // The plan's model and effort are for the plan's lead; another starts on the model chosen for it, or its own.
        let planned = onto.is_none() && instead.is_none();
        let chosen = match (&instead, &onto) {
            (Some(instead), _) => instead.model.clone(),
            (None, Some(onto)) => onto.model.clone(),
            (None, None) => implement.as_ref().and_then(|plan| plan.model.clone()),
        };
        let effort = match (planned, &onto) {
            (true, _) => implement.as_ref().and_then(|plan| plan.effort.clone()),
            (false, Some(onto)) => onto.effort.clone(),
            (false, None) => None,
        };
        // Nearly out, the lead's next step moves to a lighter model of its agent, and the thread says why.
        let auto = match planned {
            true => self.lighter_model(run, wanted, chosen.as_deref()).await,
            false => None,
        };
        let account_id = (onto.as_ref().and_then(|onto| onto.account_id.clone()))
            .or_else(|| instead.as_ref().map(|one| one.account_id.clone()))
            .or_else(|| auto.as_ref().map(|auto| auto.account_id.clone()));
        let agent_id = instead
            .as_ref()
            .map_or(wanted, |one| &one.agent_id)
            .to_owned();
        let model = auto.map(|auto| auto.model).or(chosen);
        if let Some((said, about)) = onto.as_ref().and_then(|onto| onto.said.clone()) {
            let thread = run.thread.clone();
            let last = self
                .read(move |connection| last_on(connection, &thread))
                .await?;
            // A handover to another agent or model than the thread's last is always said; the same on another account, quietly.
            let handover = last.is_none_or(|last| {
                last.agent_id != agent_id || (model.is_some() && model != last.model)
            });
            let said = out_said(said, about_of(&about), handover);
            self.say(run, said).await?;
        }
        // Another agent for the plan's lead, out or nearly out as it starts, only stands in for it: the plan's lead takes the
        // task back once it has usage again, as one handed on while it runs does. Started again on what the thread's last
        // session was on, as after a restart, a stand-in still stands in.
        let on = Choice {
            agent_id: &agent_id,
            model: model.as_deref(),
        };
        let stands_in = match (&instead, &implement) {
            (Some(_), Some(plan)) => self.stands_in_for_plan(run, plan).await?,
            _ => self.standing_again(run, on).await?,
        };
        let asked = Asked {
            thread_id: run.thread.clone(),
            agent_id,
            model,
            effort,
            account_id,
        };
        let started = self.sessions.start_standing_in(asked, stands_in).await;
        started.map_err(|not| not.error)
    }

    /// Who the thread's last session stood in for, where it was on the agent and model starting now, and still does.
    async fn standing_again(&self, run: &Run, on: Choice<'_>) -> Result<Option<StandIn>, ActError> {
        let thread = run.thread.clone();
        let last = self
            .read(move |connection| last_session(connection, &thread))
            .await?;
        let same = |last: &Planned| {
            last.agent_id == on.agent_id
                && (on.model.is_none() || last.model.as_deref() == on.model)
        };
        match last.filter(|(_, last)| same(last)) {
            None => Ok(None),
            Some((session, _)) => self.sessions.stands_in(&session).await,
        }
    }

    /// Who another agent stands in for where the plan's lead is out, or nearly out, as its step starts: the plan's lead, on
    /// its model and effort, until its account's reset.
    async fn stands_in_for_plan(
        &self,
        run: &Run,
        plan: &Planned,
    ) -> Result<Option<StandIn>, ActError> {
        let (limits, project) = (self.limits(), Some(run.project.as_str()));
        let lead = |account_id: String, until: String, why: Option<StandsInWhy>| StandIn {
            agent_id: plan.agent_id.clone(),
            model: plan.model.clone(),
            effort: plan.effort.clone(),
            account_id: Some(account_id),
            until: Some(until),
            why,
            attempt_id: None,
        };
        if let Some(out) = limits.out(&plan.agent_id, project).await? {
            return Ok(Some(lead(out.account_id, out.until, None)));
        }
        let low = limits.nearly_out(&plan.agent_id, project, plan.model.as_deref());
        Ok(low.await?.map(|low| {
            let unknown = || iso_of_millis(self.now_millis() + UNKNOWN_RESET);
            let until = low.resets_at.unwrap_or_else(unknown);
            lead(low.account_id, until, Some(StandsInWhy::Low))
        }))
    }

    /// Marks an attempt running in a session, and stops that agent where the run was stopped meanwhile: whether it runs.
    pub async fn begins(
        &self,
        run: &Run,
        attempt_id: &str,
        (session_id, thread_id): (&str, &str),
        fresh: bool,
    ) -> Result<bool, ActError> {
        let (run, attempt, session) = (run.clone(), attempt_id.to_owned(), session_id.to_owned());
        let system = self.instance.system_id.clone();
        let started = self
            .write(move |writing| run.started(writing, &system, (&attempt, &session), fresh))
            .await?;
        if started == Started::Running {
            self.freshen(thread_id);
        }
        if started == Started::Stopped {
            self.stops(thread_id).await;
        }
        Ok(started != Started::Stopped)
    }

    /// A plan's first step under way: its lead, as the plan says, on it. A lead that can't start leaves its step needing the
    /// person, who can hand it to another agent. False where it is held for its checkout instead (ADR-091).
    pub async fn starts_first(&self, run: &Run, attempt: &Attempt) -> Result<bool, ActError> {
        let placed = self.places(run, attempt, None).await?;
        if placed {
            self.leads_first(run, attempt, None).await?;
        }
        Ok(placed)
    }

    /// Where it works first: Local, its checkouts taken, or held for them, which are looked at from now on.
    async fn places(
        &self,
        run: &Run,
        attempt: &Attempt,
        lead: Option<&Onto>,
    ) -> Result<bool, ActError> {
        let placing = Placing {
            lead,
            ..Placing::default()
        };
        let placed = self.places_first(run, &attempt.id, placing).await?;
        if run.is_local() {
            self.checkouts.moved();
        }
        Ok(placed)
    }

    /// Its lead on it, placed: the plan's, or the one picked for it as it was carried on before then.
    async fn leads_first(
        &self,
        run: &Run,
        attempt: &Attempt,
        picked: Option<Onto>,
    ) -> Result<(), ActError> {
        // The plan's lead nearly out, where the project waits or asks: held or asked before it starts.
        let lead = run.steps()?.implement;
        if let Some(lead) = lead.as_ref().filter(|_| picked.is_none()) {
            let step = (StepKind::Implement, attempt, 0);
            if self.held_low(run, step, lead, false).await? {
                return Ok(());
            }
        }
        let started = match &lead {
            Some(lead) if picked.is_none() => self.leads_as_planned(run, attempt, lead).await,
            _ => self.lead_on(run, picked.clone()).await.map(Some),
        };
        let started = match (started, &lead) {
            (Err(error), Some(lead)) if picked.is_none() => {
                let step = (StepKind::Implement, attempt, 0);
                match self.waits_unstarted(run, step, lead, &error).await? {
                    true => Ok(None),
                    false => Err(error),
                }
            }
            (started, _) => started,
        };
        match started {
            // Held, or asked about, until what its worker has can take it.
            Ok(None) => {}
            Ok(Some(session)) => {
                let on = (session.as_str(), run.thread.as_str());
                self.begins(run, &attempt.id, on, false).await?;
                // Its first step has started: the issue it came from moves to In Progress, as the person would move it.
                self.changes.issues_started(&run.task);
                self.touched(run).await?;
            }
            Err(error) => {
                self.could_not_start(run, (&attempt.id, false), picked.as_ref(), error)
                    .await?;
            }
        }
        Ok(())
    }

    /// Its plan's lead on a first step: on its worker, where it runs on one and the lead is out, whichever of what it has can take
    /// it starts, one after the other. None where none could, and the step waits for the lead's reset, or asks.
    async fn leads_as_planned(
        &self,
        run: &Run,
        attempt: &Attempt,
        lead: &Planned,
    ) -> Result<Option<String>, SessionError> {
        if self
            .worker_choice(run, StepKind::Implement)
            .await?
            .is_none()
        {
            return self.lead_on(run, None).await.map(Some);
        }
        let mut tried = Vec::new();
        loop {
            let instead = self.instead_of(run, lead, StepKind::Implement, (true, &tried));
            let Some(instead) = instead.await? else {
                let step = (StepKind::Implement, attempt, 0);
                if !tried.is_empty() && self.held_low(run, step, lead, true).await? {
                    return Ok(None);
                }
                return self.lead_on(run, None).await.map(Some);
            };
            let onto = Planned {
                agent_id: instead.agent_id.clone(),
                model: instead.model.clone(),
                effort: None,
            };
            match self.lead_on(run, Some(instead.onto())).await {
                Err(SessionError::Failed(failed)) if !failed.quit && self.is_going(run).await? => {
                    tried.push(onto);
                }
                started => return started.map(Some),
            }
        }
    }

    /// Whether a step on a worker whose agent didn't start waits for its planned agent's reset, or asks about it, where that is
    /// out or nearly out; any other start that fails needs the person.
    pub(super) async fn waits_unstarted(
        &self,
        run: &Run,
        step: (StepKind, &Attempt, i64),
        planned: &Planned,
        error: &SessionError,
    ) -> Result<bool, ActError> {
        let failed = matches!(error, SessionError::Failed(failed) if !failed.quit);
        Ok(failed && self.is_going(run).await? && self.held_low(run, step, planned, true).await?)
    }

    /// A first step whose lead didn't start, or whose folder couldn't be made, needs the person: again, where it was
    /// `carried_on`. Its call names the lead picked for it, or its plan's.
    pub async fn could_not_start(
        &self,
        run: &Run,
        (attempt, carried_on): (&str, bool),
        picked: Option<&Onto>,
        error: SessionError,
    ) -> Result<(), ActError> {
        // Only Althar closing called it off: its step stays as it stands, for the next launch to carry on.
        if error.is_quit() {
            return Ok(());
        }
        let lead = run.steps()?.implement;
        let on = On {
            step: StepKind::Implement,
            round: 0,
            agent_id: (picked.map(|picked| picked.agent_id.as_str()))
                .or(lead.as_ref().map(|lead| lead.agent_id.as_str())),
        };
        let detail = self.summarized(error);
        // In the order its call keeps them: what it was picked on beside who it was.
        let asks = StuckInfo::new(on, "failed_to_start", detail.as_deref())
            .with_before("model", picked.and_then(|one| one.model.clone()), "round")
            .with_before("effort", picked.and_then(|one| one.effort.clone()), "round");
        if carried_on {
            self.stuck_again(run, attempt, asks).await.map(drop)
        } else {
            self.stuck(run, Some(attempt), asks).await.map(drop)
        }
    }

    /// Starts a step that waited for a place, now it has one, as it would have started. Its place is taken in the store, read
    /// where it is written: stopped since it was listed, it is the person's to resume. Admitted from here on, a restart
    /// carries it on as any step a restart stopped. What stood before it in the queue is placed first: of two for one Local
    /// checkout, that one has it. `turn` is let go of once it is.
    async fn starts_placed(self: &Arc<Self>, waiter: &Waiter, turn: Turn) -> Result<(), ActError> {
        let turn = turn.comes().await;
        let (attempt, task) = (waiter.id.clone(), waiter.agent.task_id.clone());
        let (system, now) = (self.instance.system_id.clone(), self.now_millis());
        let listed_on = waiter.worker.clone();
        let placed = self.write(move |writing| {
            let still = writing.read(|connection| still_waits(connection, &task, &attempt))?;
            let Some(step) = still else {
                return Ok(None);
            };
            // Moved to another place since it was let in, this one isn't its own: it waits again, for the one it goes to, which the
            // move woke the line for. A review always runs here.
            let reviews = step.key == StepKind::Review.as_str();
            if !reviews && step.run.runs_on() != listed_on {
                return Ok(None);
            }
            if step.resets_there() {
                // Held still for its limit until its worker has started it, so a restart tries it again before any session is there.
                let place = &step.waiting.place;
                let hold = place.get("usageHold").cloned().map_or_else(
                    || {
                        Ok::<_, ActError>(fields! {
                            "heldFor" => place.get("agentId").cloned(),
                            "until" => writing.timestamp()?,
                            "account" => place.get("accountId").cloned(),
                            "model" => place.get("model").cloned(),
                        })
                    },
                    Ok,
                )?;
                let held = Move {
                    to: NodeAttemptState::Held,
                    set: set!("node_attempts";
                        "hold_reason" => "usage_limit".to_owned(),
                        "output" => hold.text(),
                    ),
                    by: "Runs.startPlaced",
                };
                move_attempt(writing, &step.attempt.id, held)?;
                return Ok(Some(step));
            }
            // What the person answered stays with it until its agent has started: a start that fails loses none of it.
            let forgets = !step.waiting.is_answered();
            let admitted = Move {
                to: NodeAttemptState::Admitted,
                set: set!("node_attempts";
                    "hold_reason" => None::<String>,
                    "output" if forgets.then_some(None::<String>),
                ),
                by: "Runs.startPlaced",
            };
            let revision = move_attempt(writing, &step.attempt.id, admitted)?;
            let of = (
                AggregateType::NodeAttempt,
                step.attempt.id.as_str(),
                revision,
            );
            // How long it waited: what the first turn of the session it starts counts as waiting for a place.
            let payload = fields! {
                "node" => step.key.clone(),
                "iteration" => step.iteration,
                "placed" => step.waiting.how(),
                "waited" => (now - waited_since(&step.waiting.since, now)).max(0),
            };
            let kind = "node_attempt.admitted";
            step.run.record(writing, &system, of, (kind, payload))?;
            Ok(Some(step))
        });
        let Some(step) = placed.await? else {
            return Ok(());
        };
        self.touch(&step.run.task).await;
        if step.resets_there() {
            self.holds_changed.offer(());
            return Ok(());
        }
        if step.waiting.how() == "reset" {
            drop(turn);
            return self.resumes_placed(&step).await;
        }
        if step.waiting.is_answered() {
            drop(turn);
            // Kept through a stop before its agent had started with it.
            if step.waiting.place.get("restarted") == Some(&Json::Bool(true)) {
                self.says_restarted(&step.run, &step.attempt.node).await?;
            }
            // One whose answer can't be read any more goes on as any a restart stopped.
            let Some(kept) = KeptAnswer::read(&step.waiting.place) else {
                let ran_on = step.ran_on.clone();
                return self.carries_on_restarted(&step.on(), ran_on).await;
            };
            let waited = (kept, step.waiting.since.as_str());
            let carried = self.carries_on_answered(&step.run, &step.attempt.id, waited);
            return carried.await;
        }
        let reviews = step.key == StepKind::Review.as_str();
        match step.waiting.how() {
            how @ (RESUME | "next") if reviews => {
                drop(turn);
                let at = (&step.attempt, step.iteration);
                let on = step.waiting.place.get("reviewer").cloned();
                let on = on.or_else(|| Json::parse(&step.config).ok());
                let on = on.unwrap_or_else(|| fields! {});
                return self.review_placed(&step.run, at, &on, how == "next").await;
            }
            RESUME => {
                drop(turn);
                return self.leads_again_placed(&step).await;
            }
            "next" => {
                drop(turn);
                let its = step.run.clone();
                let open = self.read(move |connection| open_findings(connection, &its));
                let at = (step.iteration, &step.attempt);
                return self.settle_on(&step.run, at, &open.await?).await;
            }
            "start" => {}
            // What a stop cut short, or waits as nobody here can read.
            _ => {
                drop(turn);
                let ran_on = step.ran_on.clone();
                return self.carries_on_restarted(&step.on(), ran_on).await;
            }
        }
        // Where its worktree is made or set up may take a while, and it is no other's: nobody waits for that.
        let turn = step.run.is_local().then_some(turn);
        let picked = picked_in(&step.waiting.place);
        if !(self.places(&step.run, &step.attempt, picked.as_ref())).await? {
            return Ok(());
        }
        drop(turn);
        self.leads_first(&step.run, &step.attempt, picked).await
    }
}

impl Inner {
    /// Resumes a step that waited for a place after its reset, on who it was held for.
    async fn resumes_placed(self: &Arc<Self>, step: &Placed) -> Result<(), ActError> {
        let place = &step.waiting.place;
        let text = |name: &str| place.text_of(name).map(str::to_owned);
        let held = Resuming {
            attempt_id: step.attempt.id.clone(),
            step: StepKind::of(&step.key).unwrap_or(StepKind::Implement),
            round: step.iteration,
            agent_id: text("agentId").unwrap_or_default(),
            account_id: text("accountId"),
            model: text("model"),
        };
        let failing = place.get("connection").map(Failing::read);
        match self.resumes(&step.run, &held, (failing, true)).await {
            Err(SessionError::Act(error)) => Err(error),
            // Only a step its worker is to start is left to be tried again, and none of those goes on from here.
            Err(SessionError::Failed(failed)) => {
                tracing::warn!(
                    reason = failed.reason,
                    "A step back from its limit couldn't go on"
                );
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }
}

impl Inner {
    /// Carries on a step a stop had cut short, now it has the place it waited for.
    async fn leads_again_placed(self: &Arc<Self>, step: &Placed) -> Result<(), ActError> {
        let kind = StepKind::of(&step.key).unwrap_or(StepKind::Implement);
        let lead = match lead_kept(&step.waiting.place) {
            Some(lead) => lead,
            None => self.last_lead(&step.run).await?,
        };
        let about = fields! { "threadId" => &step.run.thread, "placed" => &step.attempt.id };
        let said = self.sends_by(about).await?;
        let on = (kind, step.iteration);
        self.leads_again(&step.run, &step.attempt, on, (&lead, said, true))
            .await?;
        self.touched(&step.run).await
    }
}

impl Placed {
    /// Whether it is back from its limit on the worker its run is on.
    fn resets_there(&self) -> bool {
        self.waiting.how() == "reset"
            && self.waiting.place.get("connection").is_none()
            && self.key != StepKind::Review.as_str()
            && self.run.runs_on().is_some()
    }
}

/// A step that still waits for a place, with its run as it is now.
struct Placed {
    run: Run,
    attempt: Attempt,
    key: String,
    iteration: i64,
    config: String,
    /// The agent it ran on, on its model; for one not started yet, the plan's for the step.
    ran_on: Option<Planned>,
    waiting: Waiting,
}

impl Placed {
    fn on(&self) -> OnStep {
        OnStep {
            run: self.run.clone(),
            step: StepKind::of(&self.key).unwrap_or(StepKind::Implement),
            attempt: self.attempt.clone(),
            output: None,
            input: "{}".to_owned(),
            round: self.iteration,
        }
    }
}

fn still_waits(
    connection: &Connection,
    task: &str,
    attempt: &str,
) -> Result<Option<Placed>, ActError> {
    type Row = (Option<String>, String, String, i64, String, Option<Planned>);
    let still = "SELECT a.output, a.node_id, n.node_key, n.iteration, n.config,
            coalesce(s.agent_id, json_extract(n.config, '$.agentId')) AS ran_on,
            CASE WHEN s.id IS NULL THEN json_extract(n.config, '$.model') ELSE s.model END AS ran_model
        FROM node_attempts a JOIN nodes n ON n.id = a.node_id LEFT JOIN provider_sessions s ON s.id = a.provider_session_id
        WHERE a.id = ?1 AND a.state = 'held' AND a.hold_reason = 'machine_busy'";
    let still: Option<Row> = first(connection, still, [attempt], |row| {
        let model = row.get(6)?;
        let ran_on = row.get::<_, Option<String>>(5)?.map(|agent_id| Planned {
            agent_id,
            model,
            effort: None,
        });
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            ran_on,
        ))
    })?;
    let Some(((output, node, key, iteration, config, ran_on), run)) =
        still.zip(current_run(connection, task)?)
    else {
        return Ok(None);
    };
    let waiting = Waiting::read(output.as_deref(), "");
    Ok(Some(Placed {
        run,
        attempt: Attempt {
            id: attempt.to_owned(),
            node,
        },
        key,
        iteration,
        config,
        ran_on,
        waiting,
    }))
}

impl Starts for Called {
    fn start(&self, waiter: Waiter, place: Hold) -> BoxFuture<'static, Result<(), ActError>> {
        let runs = self.runs().map(|runs| {
            let turn = runs.0.placing.turn();
            (runs, turn)
        });
        Box::pin(async move {
            let started = match runs {
                Some((runs, turn)) => runs.0.starts_placed(&waiter, turn).await,
                None => Ok(()),
            };
            drop(place);
            started
        })
    }
}

impl Runs {
    /// Starts the steps that wait for a place as each gets one, from here on.
    pub(super) fn starts_steps(&self) {
        let steps = Arc::new(self.called());
        self.0.busy.starts(Waits::Step, steps);
    }
}
