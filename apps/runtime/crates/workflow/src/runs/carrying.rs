//! A step that stopped, carried on (`carryOn`, `firstLead` and `endAttempt`,
//! packages/runtime/src/workflow/runs/recovery.ts): told what to do, handed to another agent, or given up, as the person
//! answered its call or as Althar does itself. The lead's steps here; a review's in `reviewing::carrying`.

use std::sync::Arc;

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, fields};
use althar_rt_read::standing::line::queue::Order;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::{Message, Sender};
use althar_rt_sessions::sessions::switching::HandedOn;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;

use super::capacity::OnStep;
use super::kept_answers::{accounts_there, as_picked, on_accounts_there};
use super::leading::Onto;
use super::placing::Placing;
use super::record::{Planned, Run};
use super::reviewing::{open_findings, settling};
use super::service::Inner;
use super::steps::is_open;
use super::stuck_info::{StepKind, StuckInfo};

/// What the person says of a step that needs them, or Althar for them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepAnswer {
    /// Handed to an agent: the one that was on it, or another, on what they picked.
    Retry(Picked),
    /// Its agent told what to do; `quiet` where Althar tells it, not the person.
    Tell {
        note: String,
        quiet: bool,
    },
    Abandon,
}

/// Who a step is handed to, on what was picked with them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
    pub agent_id: String,
    pub account_id: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl StepAnswer {
    /// As the record keeps it, in the order its schema has.
    pub fn json(&self) -> Json {
        match self {
            Self::Retry(picked) => fields! {
                "kind" => "retry",
                "agentId" => &picked.agent_id,
                "accountId" if picked.account_id.clone(),
                "model" if picked.model.clone(),
                "effort" if picked.effort.clone(),
            },
            Self::Tell { note, quiet } => fields! {
                "kind" => "tell",
                "note" => note,
                "quiet" if quiet.then_some(true),
            },
            Self::Abandon => fields! { "kind" => "abandon" },
        }
    }

    /// As it was kept: with a step that waits for a place, or on a card that asks for it.
    pub fn read(kept: &Json) -> Option<Self> {
        let text = |name: &str| kept.text_of(name).map(str::to_owned);
        Some(match kept.text_of("kind")? {
            "retry" => Self::Retry(Picked {
                agent_id: text("agentId")?,
                account_id: text("accountId"),
                model: text("model"),
                effort: text("effort"),
            }),
            "tell" => Self::Tell {
                note: text("note")?,
                quiet: kept.get("quiet") == Some(&Json::Bool(true)),
            },
            "abandon" => Self::Abandon,
            _ => return None,
        })
    }

    pub(super) fn picked(&self) -> Option<&Picked> {
        match self {
            Self::Retry(picked) => Some(picked),
            _ => None,
        }
    }
}

/// How a step is carried on.
#[derive(Clone, Debug)]
pub(super) struct Carrying {
    pub answer: StepAnswer,
    /// The command it is carried on by, which its words go by.
    pub envelope: Envelope,
    /// Who said so, where someone did.
    pub sender: Option<Sender>,
    /// The model Althar chose for it, before the one picked; none inside for the agent's own.
    pub model: Option<Option<String>>,
    pub effort: Option<Option<String>>,
    /// Why it carries on so, where Althar says: in place of the thread's own line for a switch.
    pub said: Option<(String, HandedOn)>,
    /// Whose doing it is, which says where a review stands among what waits for a place.
    pub by: Order,
    /// Althar's own doing, at no press of the person's: what it ends is ended by Althar.
    pub itself: bool,
    /// What the record keeps of an agent that ended without its report, with the end of a step it is handed on by.
    pub missed: Option<Json>,
}

impl Carrying {
    /// As someone said, and nothing more.
    pub fn of(answer: StepAnswer, envelope: Envelope, sender: Option<Sender>) -> Self {
        Self {
            answer,
            envelope,
            sender,
            model: None,
            effort: None,
            said: None,
            by: Order::Underway,
            itself: false,
            missed: None,
        }
    }
}

/// Who a first step no agent was on yet is carried on with.
struct FirstLead {
    lead: Onto,
    /// Not as the plan says: what a step that waits again keeps.
    picked: bool,
}

/// Whether an agent was ever on a step of a run: until then its plan says where it works, and on whom it starts.
fn ever_led(connection: &Connection, execution: &str) -> Result<bool, ReadError> {
    let led = "SELECT 1 FROM nodes n JOIN node_attempts a ON a.node_id = n.id
      WHERE n.execution_id = ?1 AND a.provider_session_id IS NOT NULL LIMIT 1";
    Ok(first(connection, led, [execution], |_| Ok(()))?.is_some())
}

/// What the lead is told as its step goes on, where nobody told it anything.
fn carries_on_words(run: &Run) -> &'static str {
    match run.plan {
        None => {
            "Carry on with the task from where it stands: what the person asked you last. When it's done, call Althar's finish_step tool with your summary."
        }
        Some(_) => {
            "Carry on with the task from where it stands. When it's done, call Althar's finish_step tool with your summary."
        }
    }
}

impl Inner {
    /// Whether a step is still its attempt's, unended in a run going on: not where its report was kept first, which carried the
    /// run on itself, nor where its run stopped, which cut it short.
    async fn still_open(&self, run: &Run, attempt_id: Option<&str>) -> Result<bool, ActError> {
        let Some(attempt) = attempt_id.map(str::to_owned) else {
            return Ok(true);
        };
        let run = run.clone();
        self.read(move |connection| Ok(is_open(connection, &attempt)? && run.is_going(connection)?))
            .await
    }

    /// Who a first step no agent was on yet is carried on with: who was picked now, on what they were picked with, or on what
    /// its call names, picked before; else the plan's own, on what the plan says, none where it is told rather than handed to
    /// anyone.
    async fn first_lead(
        &self,
        run: &Run,
        info: &StuckInfo,
        carrying: &Carrying,
    ) -> Result<Option<FirstLead>, ActError> {
        if info.step() != StepKind::Implement {
            return Ok(None);
        }
        let (execution, thread) = (run.execution.clone(), run.thread.clone());
        let (led, held) = self
            .read(move |connection| {
                let held = "SELECT 1 FROM provider_sessions WHERE thread_id = ?1 LIMIT 1";
                Ok((
                    ever_led(connection, &execution)?,
                    first(connection, held, [&thread], |_| Ok(()))?.is_some(),
                ))
            })
            .await?;
        if led {
            return Ok(None);
        }
        let implement = run.steps()?.implement;
        let retry = carrying.answer.picked();
        let plans = implement.as_ref().map(|plan| plan.agent_id.as_str());
        let agent_id = retry.map(|retry| retry.agent_id.as_str());
        let Some(agent_id) = agent_id.or(info.agent_id()) else {
            return Ok(None);
        };
        let before_it = info.picked().filter(|_| retry.is_none());
        let plans_own = Some(agent_id) == plans && info.model().is_none() && before_it.is_none();
        if retry.is_none() && plans_own {
            return Ok(None);
        }
        let before = Some(info).filter(|info| info.agent_id() == Some(agent_id));
        // The plan's model and effort are for its lead, and only where no session on the thread has its own.
        let planned = implement
            .as_ref()
            .filter(|plan| plan.agent_id == agent_id && !held);
        let known = |said: Option<&str>, plan: Option<&String>| {
            said.map(str::to_owned).or_else(|| plan.cloned())
        };
        let model = carrying
            .model
            .clone()
            .or_else(|| retry?.model.clone().map(Some));
        let effort = carrying
            .effort
            .clone()
            .or_else(|| retry?.effort.clone().map(Some));
        let lead = Onto {
            agent_id: agent_id.to_owned(),
            model: model.unwrap_or_else(|| {
                let said = before.and_then(StuckInfo::model);
                known(said, planned.and_then(|plan| plan.model.as_ref()))
            }),
            effort: effort.unwrap_or_else(|| {
                let said = before.and_then(StuckInfo::effort);
                known(said, planned.and_then(|plan| plan.effort.as_ref()))
            }),
            account_id: match retry {
                Some(retry) => retry.account_id.clone(),
                None => before_it.and_then(|picked| picked.account_id),
            },
            said: None,
        };
        let on = Planned {
            agent_id: lead.agent_id.clone(),
            model: lead.model.clone(),
            effort: lead.effort.clone(),
        };
        let picked = lead.account_id.is_some() || Some(&on) != implement.as_ref();
        Ok(Some(FirstLead { lead, picked }))
    }

    /// Places a step carried on (answered, resumed, or let go on) whose task was never placed, as where its folder couldn't be
    /// made, or it was stopped while it waited for its checkout: its lead never starts in the person's checkout as it is. True
    /// where it is placed; else it waits for its checkout, or on the person, as a first step does.
    async fn places_again(
        &self,
        run: &Run,
        attempt_id: &str,
        lead: Option<&Onto>,
    ) -> Result<bool, ActError> {
        // Once an agent was on a step of the run, its folder is where its work is, wherever its plan said, and moves with it.
        let execution = run.execution.clone();
        let led = self.read(move |connection| ever_led(connection, &execution));
        if !(self.checkouts.is_unplaced(&run.task, led.await?)).await? {
            return Ok(true);
        }
        let placing = Placing {
            held: None,
            lead,
            carried_on: true,
        };
        let placed = self.places_first(run, attempt_id, placing).await?;
        self.checkouts.moved();
        Ok(placed)
    }

    /// Carries a step on that stopped: its agent, or the one picked, on its thread, told again what the step is, or what the
    /// person said; or gives it up.
    pub(super) fn carries_on<'a>(
        self: &'a Arc<Self>,
        run: &'a Run,
        attempt_id: Option<&'a str>,
        info: &'a StuckInfo,
        mut carrying: Carrying,
    ) -> BoxFuture<'a, Result<(), SessionError>> {
        Box::pin(async move {
            // Tried again on an agent that couldn't start, it goes on what was picked for it then, but for an account removed
            // since.
            let there = self.read(accounts_there).await?;
            let answer = as_picked(info, carrying.answer);
            let (info, answer) = on_accounts_there(info.clone(), answer, &there);
            carrying.answer = answer;
            match info.step() {
                StepKind::Review => {
                    Box::pin(self.carries_review_on(run, attempt_id, &info, carrying)).await
                }
                _ => Box::pin(self.carries_lead_on(run, attempt_id, &info, carrying)).await,
            }
        })
    }

    async fn carries_lead_on(
        &self,
        run: &Run,
        attempt_id: Option<&str>,
        info: &StuckInfo,
        carrying: Carrying,
    ) -> Result<(), SessionError> {
        let step = info.step();
        if carrying.answer == StepAnswer::Abandon {
            let actor = &carrying.envelope.actor_id;
            return Ok(self.gives_up(run, attempt_id, (step, actor)).await?);
        }
        // Not where it reported as it was handed on: the agent that reported stays its lead, and isn't told to carry on with
        // what it finished.
        if !self.still_open(run, attempt_id).await? {
            return Ok(());
        }
        let first = self.first_lead(run, info, &carrying).await?;
        // Never placed, its lead starts nowhere yet: what it is told waits for it in its thread.
        if step == StepKind::Implement
            && let Some(attempt_id) = attempt_id
        {
            let lead = (first.as_ref()).filter(|first| first.picked);
            let lead = lead.map(|first| &first.lead);
            if !self.places_again(run, attempt_id, lead).await? {
                if matches!(carrying.answer, StepAnswer::Tell { .. }) {
                    self.tells(run, carrying).await?;
                }
                return Ok(self.touched(run).await?);
            }
        }
        // One told rather than handed on goes to who was picked for it before, where someone was.
        let tells = matches!(carrying.answer, StepAnswer::Tell { .. });
        let picked = match carrying.answer.picked() {
            Some(picked) => Some(picked.clone()),
            None => info.picked().filter(|_| tells),
        };
        let onto = match first {
            Some(first) => Some(first.lead),
            None => picked.map(|picked| Onto {
                agent_id: picked.agent_id.clone(),
                model: (carrying.model.clone().flatten()).or_else(|| picked.model.clone()),
                effort: (carrying.effort.clone().flatten()).or_else(|| picked.effort.clone()),
                account_id: picked.account_id.clone(),
                said: None,
            }),
        };
        let onto = onto.map(|onto| Onto {
            said: carrying.said.clone(),
            ..onto
        });
        let starting = self.starts_told(run, (step, attempt_id), onto, carrying);
        let starting: BoxFuture<'_, _> = Box::pin(starting);
        if !(self.sessions.starting_told(&run.thread, starting)).await? {
            return Ok(());
        }
        self.sessions.wake(&run.thread);
        Ok(self.touched(run).await?)
    }

    /// The lead of a step carried on, started or kept, and told how: whether the step still goes on with it.
    async fn starts_told(
        &self,
        run: &Run,
        (step, attempt_id): (StepKind, Option<&str>),
        onto: Option<Onto>,
        carrying: Carrying,
    ) -> Result<bool, SessionError> {
        let tells = matches!(carrying.answer, StepAnswer::Tell { .. });
        let session = self.lead_on(run, onto).await?;
        // The words before the step says it runs, which is when it stops keeping them.
        if tells && self.still_open(run, attempt_id).await? {
            self.tells(run, carrying.clone()).await?;
        }
        if let Some(attempt_id) = attempt_id {
            let on = (session.as_str(), run.thread.as_str());
            if !self.begins(run, attempt_id, on, true).await?
                || !self.still_open(run, Some(attempt_id)).await?
            {
                return Ok(false);
            }
        }
        if !tells {
            let words = match step {
                StepKind::Settle => {
                    let its = run.clone();
                    let open = self.read(move |connection| open_findings(connection, &its));
                    settling(&open.await?)
                }
                _ => carries_on_words(run).to_owned(),
            };
            let message = Message {
                quiet: true,
                ..Message::of(carrying.envelope, &run.thread, &words)
            };
            self.sessions.send(message).await?;
        }
        Ok(true)
    }

    /// Tries a step again by itself on `lead`, on its model and effort, told to carry on by a command of this `payload`.
    pub(super) async fn tried_again(
        self: &Arc<Self>,
        on: &OnStep,
        asked: &StuckInfo,
        (lead, payload): (Planned, Json),
    ) -> Result<(), SessionError> {
        let onto = Picked {
            agent_id: lead.agent_id,
            ..Picked::default()
        };
        let carrying = Carrying {
            model: Some(lead.model),
            effort: Some(lead.effort),
            itself: true,
            ..Carrying::of(StepAnswer::Retry(onto), self.sends_by(payload).await?, None)
        };
        self.carries_on(&on.run, Some(&on.attempt.id), asked, carrying)
            .await
    }

    /// Tells the lead what the person said, where they said something.
    pub(super) async fn tells(&self, run: &Run, carrying: Carrying) -> Result<(), ActError> {
        let StepAnswer::Tell { note, quiet } = &carrying.answer else {
            return Ok(());
        };
        let message = Message {
            sender: carrying.sender.unwrap_or(Sender::Internal),
            quiet: *quiet,
            ..Message::of(carrying.envelope, &run.thread, note)
        };
        self.sessions.send(message).await.map(drop)
    }
}
