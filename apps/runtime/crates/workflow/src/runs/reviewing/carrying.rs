//! A review that stopped, carried on (`carryOn`, `reviewOn` of a review's placing and `resume`,
//! packages/runtime/src/workflow/runs/recovery.ts and runs.ts): its round starts again, on an attempt of its own, on the
//! reviewer it had or another; or its task goes on without it.

use std::sync::Arc;

use althar_domain::NodeAttemptState;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::{Message, Sender};
use althar_rt_sessions::sessions::switching::HandedOn;
use althar_rt_store::{ActError, ReadError, content};
use futures_util::future::BoxFuture;

use super::super::admission::Attempt;
use super::super::capacity::{About, Instead, out_said};
use super::super::carrying::{Carrying, Picked, StepAnswer};
use super::super::letting_go::ends_attempt;
use super::super::record::{Planned, Run};
use super::super::service::{Inner, Runs};
use super::super::stuck_info::{StepKind, StuckInfo};
use super::round::{Round, last_summary, review_thread};
use super::{Reviewing, step_on};

/// The fact that a step's agent ended without its report, which model it was, and who the step went to.
pub(in crate::runs) const NO_REPORT: &str = "node_attempt.no_report";

/// What the lead said as it settled the round before a round after the first, which that round reads.
fn settled_before(
    connection: &Connection,
    run: &Run,
    round: i64,
) -> Result<Option<String>, ReadError> {
    match round > 0 {
        true => last_summary(connection, run, StepKind::Settle),
        false => Ok(None),
    }
}

impl Inner {
    async fn settled_before(&self, run: &Run, round: i64) -> Result<Option<String>, ActError> {
        let its = run.clone();
        self.read(move |connection| settled_before(connection, &its, round))
            .await
    }

    /// Carries a review on that stopped: its round again, on the reviewer it is handed to or, told what to do, its own; or goes
    /// on without it, with what it found left open.
    pub(in crate::runs) async fn carries_review_on(
        self: &Arc<Self>,
        run: &Run,
        attempt_id: Option<&str>,
        info: &StuckInfo,
        carrying: Carrying,
    ) -> Result<(), SessionError> {
        let gives_up = carrying.answer == StepAnswer::Abandon;
        let handed = carrying.answer.picked().cloned();
        let ends = match gives_up {
            true => (NodeAttemptState::Cancelled, fields! { "skipped" => true }),
            false => {
                let to = handed.as_ref().map(|picked| picked.agent_id.as_str());
                let to = to.or(info.agent_id());
                (NodeAttemptState::Failed, fields! { "handedTo" => to })
            }
        };
        let (of, attempt) = (run.clone(), attempt_id.map(str::to_owned));
        let actor = match carrying.itself {
            true => self.instance.system_id.clone(),
            false => carrying.envelope.actor_id.clone(),
        };
        let (system, missed) = (self.instance.system_id.clone(), carrying.missed);
        let ended = self.write(move |writing: &Writing<'_>| {
            let missed = missed.map(|missed| (system.as_str(), missed));
            if !ends_attempt(writing, (&of, &actor), attempt.as_deref(), ends, missed)? {
                return Ok(false);
            }
            if gives_up {
                let said = content!(Notice;
                    "source" => "runtime",
                    "severity" => "info",
                    "title" => "The review stopped: gone on without it, with what it found left open.",
                );
                of.say(writing, &said)?;
            }
            Ok(true)
        });
        if !ended.await? {
            return Ok(());
        }
        if gives_up {
            return Ok(Runs(self.clone()).conclude(run).await?);
        }
        // A review starts on its own thread, so why it moved is said in the task's. Another agent takes it over; the same on
        // another of its accounts goes on quietly.
        if let Some((said, about)) = carrying.said {
            let same = handed.as_ref().map(|picked| picked.agent_id.as_str()) == info.agent_id();
            let about = match about {
                HandedOn::Limit => About::Limit,
                HandedOn::Stall { .. } => About::Stall,
            };
            self.say(run, out_said(said, about, handed.is_none() || !same))
                .await?;
        }
        let round = info.round();
        let reviewing = Reviewing {
            settled: self.settled_before(run, round).await?,
            picked: handed.map(|picked| Picked {
                model: carrying.model.flatten().or(picked.model),
                effort: carrying.effort.flatten().or(picked.effort),
                ..picked
            }),
            // As the person said, or as Althar carries it on: a place of its own, not the lead's.
            resumed: Some((self.last_lead(run).await?, carrying.by)),
        };
        let task = run.task.clone();
        let its = move |connection: &Connection| review_thread(connection, &task);
        // Nothing to tell, its first turn waits for no words.
        let tells = matches!(carrying.answer, StepAnswer::Tell { .. });
        let on = self.read(its.clone()).await?.filter(|_| tells);
        let starting: BoxFuture<'_, Result<(), SessionError>> = Box::pin(async {
            let started = self.reviews(run, round, reviewing).await?;
            let StepAnswer::Tell { note, quiet } = carrying.answer else {
                return Ok(());
            };
            if let Some(thread) = self.read(its).await?.filter(|_| started.is_some()) {
                let message = Message {
                    sender: carrying.sender.unwrap_or(Sender::Internal),
                    quiet,
                    ..Message::of(carrying.envelope, &thread, &note)
                };
                self.sessions.send(message).await?;
            }
            Ok(())
        });
        match on {
            Some(thread) => self.sessions.starting_told(&thread, starting).await,
            None => starting.await,
        }
    }

    /// The round of review a stop cut short, again: on the reviewer it ran on, with what the lead settled before it.
    pub(in crate::runs) async fn reviews_again(
        self: &Arc<Self>,
        run: &Run,
        round: i64,
        (reviewer, lead): (Picked, Planned),
    ) -> Result<(), ActError> {
        let reviewing = Reviewing {
            settled: self.settled_before(run, round).await?,
            picked: Some(reviewer),
            resumed: Some((lead, althar_rt_read::standing::line::queue::Order::Person)),
        };
        self.reviews(run, round, reviewing).await.map(drop)
    }

    /// A round of review that waited for a place, now it has one: on the reviewer it waited with. After the lead's step
    /// (`steers`), the plan's reviewer, nearly out since it waited, goes as at once: elsewhere, held or asked about.
    pub(in crate::runs) async fn review_placed(
        &self,
        run: &Run,
        (attempt, round): (&Attempt, i64),
        step: &Json,
        steers: bool,
    ) -> Result<(), ActError> {
        let planned = run.steps()?.review;
        let its = Planned::of(step);
        let planned = planned.filter(|planned| {
            steers
                && its
                    .as_ref()
                    .is_some_and(|its| its.agent_id == planned.agent_id)
        });
        let mut instead: Option<Instead> = None;
        if let Some(planned) = &planned {
            instead = (self.instead_of(run, planned, StepKind::Review, (false, &[]))).await?;
            let at = (StepKind::Review, attempt, round);
            if instead.is_none() && self.held_low(run, at, planned, false).await? {
                return self.touched(run).await;
            }
        }
        let step = match (&instead, &planned) {
            (Some(instead), Some(planned)) => step_on((step, planned), Some(instead), None),
            _ => step.clone(),
        };
        let Some(step) = Planned::of(&step) else {
            return Err(
                ReadError::unreadable("a review that waited for a place", "no agent").into(),
            );
        };
        let on = Round {
            round,
            settled: self.settled_before(run, round).await?,
            step,
            account_id: instead.map(|instead| instead.account_id),
        };
        self.review_on(run, attempt, on).await?;
        self.touched(run).await
    }
}
