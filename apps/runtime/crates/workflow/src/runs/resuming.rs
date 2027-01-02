//! A step held for a reset, the connection or a cause on this computer, going on again (`resumeHeld`,
//! packages/runtime/src/workflow/runs/recovery.ts): on the agent, account and model it was held for, once it has a place among
//! the agents at work here; until then it waits for one.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_domain::{AggregateType, NodeAttemptState};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{Envelope, fields, set};
use althar_rt_place::agents::accounts::limits::Choice;
use althar_rt_read::standing::line::queue::Order;
use althar_rt_sessions::sessions::errors::{SessionError, SessionFailed};
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::carrying::{Carrying, Picked, StepAnswer};
use super::connection::tries_of;
use super::kept_answers::asked_again;
use super::record::Run;
use super::reviewing::review_thread;
use super::service::Inner;
use super::stuck_info::{On, StepKind, StuckInfo};
use crate::busy::Entering;

/// What a step's agent is told, quietly, as its turn is sent again once its service answers.
const RECONNECTED: &str = "Your last turn stopped because the connection to your model's service failed. It's back: carry on from where you were.";

/// What it is told once what stopped it on this computer is gone (DEV-285).
const CAUSE_GONE: &str = "Your last turn stopped for a problem on this computer, not your model's service. It's put right now: carry on from where you were.";

/// A step that goes on again, and who on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Resuming {
    pub attempt_id: String,
    pub step: StepKind,
    pub round: i64,
    pub agent_id: String,
    pub account_id: Option<String>,
    pub model: Option<String>,
}

impl Resuming {
    fn choice(&self) -> Choice<'_> {
        Choice {
            agent_id: &self.agent_id,
            model: self.model.as_deref(),
        }
    }
}

/// What it was held for, where that wasn't a usage limit: its service, which had failed `tries` times in a row, or a cause on
/// this computer that is gone now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Failing {
    pub tries: i64,
    pub local: bool,
}

impl Failing {
    fn json(self) -> Json {
        fields! { "tries" => self.tries, "local" if self.local.then_some(true) }
    }

    pub fn read(kept: &Json) -> Self {
        Self {
            tries: tries_of(Some(kept)),
            local: kept.get("local") == Some(&Json::Bool(true)),
        }
    }
}

/// A step's state, what it is held for, and what it keeps.
type Stands = (String, Option<String>, Option<String>);

/// Where a step stands as it is about to go on.
fn stands(connection: &Connection, attempt: &str) -> Result<Stands, ReadError> {
    let stands = "SELECT state, hold_reason, output FROM node_attempts WHERE id = ?1";
    let stands = first(connection, stands, [attempt], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })?;
    Ok(stands.unwrap_or_default())
}

/// The steps held for a reset whose agents are being started on their workers now: each stays held until its agent is there, so a
/// start that fails is tried again, and only one start has it meanwhile. Cloning it shares it.
#[derive(Clone, Default)]
pub(super) struct ResumingThere(Arc<Mutex<HashSet<String>>>);

impl ResumingThere {
    fn all(&self) -> MutexGuard<'_, HashSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_resuming(&self, attempt: &str) -> bool {
        self.all().contains(attempt)
    }

    /// Has a step's start for as long as it is held; none where another has it.
    fn begin(&self, attempt: &str) -> Option<Begun> {
        let begun = self.all().insert(attempt.to_owned());
        begun.then(|| Begun(self.clone(), attempt.to_owned()))
    }
}

/// A held step's start on its worker, until it is let go of.
struct Begun(ResumingThere, String);

impl Drop for Begun {
    fn drop(&mut self) {
        self.0.all().remove(&self.1);
    }
}

impl Inner {
    /// Has a step go on again now what it was held for is over. `placed`, it waited for a place after that, and has one now.
    pub(super) async fn resumes(
        self: &Arc<Self>,
        run: &Run,
        held: &Resuming,
        (failing, placed): (Option<Failing>, bool),
    ) -> Result<(), SessionError> {
        let worker = match failing.is_none() && !placed {
            true => self.worker_choice(run, held.step).await?,
            false => None,
        };
        // Held still while its worker starts its agent: one start has it, and the loop that looks at what is held finds it busy.
        let begun = match &worker {
            Some(_) => self.resuming_there.begin(&held.attempt_id),
            None => None,
        };
        if worker.is_some() && begun.is_none() {
            return Ok(());
        }
        let reason = match failing {
            None => "usage_limit",
            Some(_) => "agent_unavailable",
        };
        let place = {
            let held = held.clone();
            move |usage_hold: Option<Json>| {
                fields! {
                    "how" => "reset",
                    "agentId" => held.agent_id,
                    "accountId" => held.account_id,
                    "model" => held.model,
                    "connection" if failing.map(Failing::json),
                    "usageHold" if usage_hold,
                }
            }
        };
        // Back from the connection, it keeps how often its service failed, so one that keeps failing comes to the person.
        let tries = failing.map_or(0, |failing| failing.tries);
        let output = (tries > 0).then(|| fields! { "tries" => tries }.text());
        let (of, attempt, admits) = (run.clone(), held.attempt_id.clone(), self.own());
        let review = held.step == StepKind::Review;
        let (system, busy) = (self.instance.system_id.clone(), self.busy.clone());
        let there = worker.is_some();
        let resumed = self.write(move |writing| {
            // Stopped meanwhile, it waits for the person to resume it, not for the reset; handed to another agent by them, it
            // isn't held for the reset any more, though it may wait for a place.
            let (state, held_for, kept) =
                writing.read(|connection| stands(connection, &attempt).map_err(ActError::from))?;
            let waits = match placed {
                true => state == "admitted",
                false => state == "held" && held_for.as_deref() == Some(reason),
            };
            if !waits || !of.reads_going(writing)? {
                return Ok(None);
            }
            // The work of a task under way. One that waited for its place holds it as it starts.
            let asked = Entering {
                review,
                order: Order::Underway,
                ..Entering::first(&of.task)
            };
            let room = match placed {
                true => None,
                false => admits.enter(writing, &asked)?,
            };
            if !placed && room.is_none() {
                let kept = kept
                    .filter(|_| there)
                    .and_then(|kept| Json::parse(&kept).ok());
                (admits.admitting()).wait_for_place(writing, &of, &attempt, place(kept), None)?;
                touch_card(writing, &of.task)?;
                let busy = busy.clone();
                writing.once_kept(move || busy.wake());
                return Ok(None);
            }
            if there {
                return Ok(Some(room));
            }
            let runs = Move {
                to: NodeAttemptState::Running,
                set: set!("node_attempts"; "hold_reason" => None::<String>, "output" => output),
                by: "runRecovery.resumeHeld",
            };
            let revision = move_attempt(writing, &attempt, runs)?;
            let of_it = (AggregateType::NodeAttempt, attempt.as_str(), revision);
            of.record(
                writing,
                &system,
                of_it,
                ("node_attempt.resumed", fields! {}),
            )?;
            Ok(Some(room))
        });
        let Some(_place) = resumed.await? else {
            return Ok(());
        };
        if let Some(worker) = &worker
            && !self.limits().agent_off(&held.agent_id).await?
            && let Some(why) = worker.refuses(held.choice())
        {
            return Err(SessionFailed::said(&held.agent_id, why).into());
        }
        let resumed = fields! { "threadId" => &run.thread, "resumed" => &held.attempt_id };
        let envelope = self.sends_by(resumed).await?;
        let there = worker.is_some();
        let goes_on = match failing {
            Some(failing) => self.goes_on_there(run, held, (failing, &envelope)).await,
            None => Ok(false),
        };
        if matches!(goes_on, Ok(true)) {
            return Ok(());
        }
        let on = On {
            step: held.step,
            round: held.round,
            agent_id: Some(&held.agent_id),
        };
        let why = match failing {
            None => "usage_limit",
            Some(_) => "transient",
        };
        let info = StuckInfo::new(on, why, None);
        let again = StepAnswer::Retry(Picked {
            agent_id: held.agent_id.clone(),
            account_id: held.account_id.clone(),
            model: held.model.clone(),
            effort: None,
        });
        let carrying = Carrying {
            itself: true,
            ..Carrying::of(again.clone(), envelope, None)
        };
        let carried = match goes_on {
            Ok(_) => {
                self.carries_on(run, Some(&held.attempt_id), &info, carrying)
                    .await
            }
            Err(error) => Err(error.into()),
        };
        // One a worker is still to start stays held, and is tried again.
        if there {
            return carried;
        }
        let Err(error) = carried else {
            return Ok(());
        };
        if error.is_quit() {
            return Ok(());
        }
        // Its hold is over, so nothing tries it again: an agent that can't start, or be told, leaves the step needing
        // the person.
        let failed = ("failed_to_start", self.summarized(error));
        let asks = asked_again(&info, &again, failed);
        self.stuck(run, Some(&held.attempt_id), asks).await?;
        Ok(())
    }

    /// The thread a step's agent works on: a review's own, the task's for the rest.
    pub(super) async fn thread_on(&self, run: &Run, step: StepKind) -> Result<String, ActError> {
        if step != StepKind::Review {
            return Ok(run.thread.clone());
        }
        let task = run.task.clone();
        let thread = self.read(move |connection| review_thread(connection, &task));
        Ok(thread.await?.unwrap_or_else(|| run.thread.clone()))
    }

    /// Its turn again, in the session it was in, where that is still there on the agent it was on: whether it is.
    async fn goes_on_there(
        &self,
        run: &Run,
        held: &Resuming,
        (failing, envelope): (Failing, &Envelope),
    ) -> Result<bool, ActError> {
        let thread = self.thread_on(run, held.step).await?;
        let live = self.sessions.on(&thread);
        if !live.is_some_and(|on| on.account.agent_id == held.agent_id && !on.summary().stopping) {
            return Ok(false);
        }
        let (title, words) = match failing.local {
            true => ("What stopped it is gone: carrying on.", CAUSE_GONE),
            false => ("The connection is back.", RECONNECTED),
        };
        let said =
            content! { Notice; "source" => "runtime", "severity" => "info", "title" => title };
        let of = run.clone();
        self.write(move |writing| of.say(writing, &said)).await?;
        let message = Message {
            quiet: true,
            ..Message::of(envelope.clone(), &thread, words)
        };
        self.sessions.send(message).await?;
        self.sessions.wake(&thread);
        self.touched(run).await?;
        Ok(true)
    }
}
