//! A step that stopped, carried on (`carryOn`, `firstLead` and `endAttempt`,
//! packages/runtime/src/workflow/runs/recovery.ts): told what to do, handed to another agent, or given up, as the person
//! answered its call or as Althar does itself. The lead's steps, so far: a review's comes with the reviews.

use althar_domain::{AggregateType, NodeAttemptState, RunState};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{Envelope, Writing, fields, set};
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::{Message, Sender};
use althar_rt_sessions::sessions::switching::HandedOn;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::kept_answers::{accounts_there, as_picked, on_accounts_there};
use super::leading::Onto;
use super::placing::Placing;
use super::record::{Planned, Run};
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

/// Whether a run is a round of work after a plan, which its first step says where it started.
fn is_round(connection: &Connection, run: &Run) -> Result<bool, ReadError> {
    if run.plan.is_some() {
        return Ok(false);
    }
    let input = "SELECT json_type(a.input, '$.round') IS NOT NULL FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      WHERE n.execution_id = ?1 AND n.node_key = 'implement' ORDER BY a.admitted_at, a.rowid LIMIT 1";
    Ok(first(connection, input, [&run.execution], |row| row.get(0))?.unwrap_or(false))
}

/// What isn't carried on here yet, of a step and what it is answered.
pub(super) fn not_carried(
    connection: &Connection,
    run: &Run,
    step: StepKind,
    gives_up: bool,
) -> Result<Option<ActError>, ReadError> {
    Ok(match (step, gives_up) {
        (StepKind::Review, _) => Some(ActError::owed("carrying a review on")),
        (StepKind::Publish, _) => Some(ActError::owed("carrying a run's own publishing on")),
        (StepKind::Implement, true) if is_round(connection, run)? => {
            Some(ActError::owed("giving up a round of work after its plan"))
        }
        (StepKind::Settle, false) => Some(ActError::owed("settling what a review found")),
        _ => None,
    })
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

    /// Carries a lead's step on that stopped: its agent, or the one picked, on the task's thread, told again what the step is,
    /// or what the person said; or gives it up.
    pub(super) async fn carries_on(
        &self,
        run: &Run,
        attempt_id: Option<&str>,
        info: &StuckInfo,
        mut carrying: Carrying,
    ) -> Result<(), SessionError> {
        // Tried again on an agent that couldn't start, it goes on what was picked for it then, but for an account removed since.
        let there = self.read(accounts_there).await?;
        let answer = as_picked(info, carrying.answer);
        let (info, answer) = on_accounts_there(info.clone(), answer, &there);
        carrying.answer = answer;
        let info = &info;
        let (of, step) = (run.clone(), info.step());
        let gives_up = carrying.answer == StepAnswer::Abandon;
        let owed = self.read(move |connection| not_carried(connection, &of, step, gives_up));
        if let Some(owed) = owed.await? {
            return Err(owed.into());
        }
        if gives_up {
            return Ok(self.gives_up(run, attempt_id, &carrying.envelope).await?);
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
                return Ok(());
            }
        }
        if !tells {
            self.tells(run, carrying).await?;
        }
        self.sessions.wake(&run.thread);
        Ok(self.touched(run).await?)
    }

    /// Tells the lead what the person said, or, where they said nothing, to carry on, quietly.
    pub(super) async fn tells(&self, run: &Run, carrying: Carrying) -> Result<(), ActError> {
        let message = match &carrying.answer {
            StepAnswer::Tell { note, quiet } => Message {
                sender: carrying.sender.unwrap_or(Sender::Internal),
                quiet: *quiet,
                ..Message::of(carrying.envelope, &run.thread, note)
            },
            _ => Message {
                quiet: true,
                ..Message::of(carrying.envelope, &run.thread, carries_on_words(run))
            },
        };
        self.sessions.send(message).await.map(drop)
    }

    /// The step given up, and its run with it: its task waits on the person, with what it committed.
    async fn gives_up(
        &self,
        run: &Run,
        attempt_id: Option<&str>,
        by: &Envelope,
    ) -> Result<(), ActError> {
        let (of, attempt) = (run.clone(), attempt_id.map(str::to_owned));
        let (system, actor) = (self.instance.system_id.clone(), by.actor_id.clone());
        let given_up = self.write(move |writing: &Writing<'_>| {
            if let Some(attempt) = &attempt
                && !gives_up_attempt(writing, &of, attempt, &actor)?
            {
                return Ok(false);
            }
            of.ends(writing, &system, RunState::Cancelled)?;
            touch_card(writing, &of.task)?;
            Ok(true)
        });
        if given_up.await? {
            self.changes.rests(&run.task).await;
        }
        Ok(())
    }
}

/// Ends an attempt the person gives up; false where it ended meanwhile, or was cut short with its run.
fn gives_up_attempt(
    writing: &Writing<'_>,
    run: &Run,
    attempt: &str,
    actor: &str,
) -> Result<bool, ActError> {
    let open = writing.read(|connection| is_open(connection, attempt).map_err(ActError::from))?;
    if !open || !run.reads_going(writing)? {
        return Ok(false);
    }
    let output = fields! { "abandoned" => true };
    // One held for a limit ends with its hold.
    let ends = Move {
        to: NodeAttemptState::Cancelled,
        set: set!("node_attempts";
            "hold_reason" => None::<String>,
            "output" => output.text(),
            "ended_at" => writing.timestamp()?,
        ),
        by: "runRecovery.carryOn",
    };
    let revision = move_attempt(writing, attempt, ends)?;
    let node: Option<String> = writing.read(|connection| {
        let node = "SELECT node_id FROM node_attempts WHERE id = ?1";
        first(connection, node, [attempt], |row| row.get(0)).map_err(ActError::from)
    })?;
    if let Some(node) = node {
        writing.change(&node, &set!("nodes"; "state" => "cancelled".to_owned()))?;
    }
    let of = (AggregateType::NodeAttempt, attempt, revision);
    run.record(writing, actor, of, ("node_attempt.cancelled", output))?;
    Ok(true)
}
