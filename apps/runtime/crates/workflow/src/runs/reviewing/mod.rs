//! A round of review (`review` and `reviewOn`, packages/runtime/src/workflow/runs/runs.ts; docs/architecture/05, "The review
//! loop"): the plan's reviewer, or another picked for it, on a thread of its own that spans the rounds, reads a copy of the work
//! as it stands. A reviewer that can't start leaves the step needing the person. What it found the lead settles
//! ([`settling`]), and the reviewer then checks the fixes, and only them.

mod carrying;
mod findings;
mod round;
mod settling;

use std::sync::Arc;

use althar_domain::NodeAttemptState;
use althar_record::json::Json;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{fields, set};
use althar_rt_read::standing::line::queue::Order;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, content};
use futures_util::future::BoxFuture;

pub(super) use self::carrying::NO_REPORT;
pub(super) use self::findings::{Found, open_findings, settling, unsettled};
pub(super) use self::round::review_thread;
use super::admission::Attempt;
use super::after_stop::{RESUME, lead_json};
use super::capacity::Instead;
use super::carrying::Picked;
use super::record::{Planned, Run};
use super::service::{Inner, Runs};
use super::stuck_info::{On, StepKind, StuckInfo};
use super::watching::Called;
use crate::busy::{Entering, Follows};
use crate::changes::ship::reviewing::Reviews;

/// How a round of review comes.
#[derive(Clone, Debug, Default)]
pub(super) struct Reviewing {
    /// What the lead said as it settled the round before, which this one reads.
    pub settled: Option<String>,
    /// Who reviews, on what, where someone picked; else the plan's reviewer, unless it is out of usage and the project moves on.
    pub picked: Option<Picked>,
    /// It is carried on, in a place of its own, with who leads the task by then: at once as the person has it, or as Althar does.
    /// None, after the lead's step, in its place.
    pub resumed: Option<(Planned, Order)>,
}

/// The review's step, on who reviews it now.
fn step_on(plan: (&Json, &Planned), instead: Option<&Instead>, picked: Option<&Picked>) -> Json {
    let (config, planned) = plan;
    let mut step = config.clone();
    let mut sets = |name: &str, value: Option<String>| step.set_before(name, value, &[]);
    if let Some(instead) = instead {
        sets("agentId", Some(instead.agent_id.clone()));
        sets("model", instead.model.clone());
        return step;
    }
    let Some(picked) = picked else {
        return step;
    };
    let same = picked.agent_id == planned.agent_id;
    let (model, effort) = (picked.model.clone(), picked.effort.clone());
    match (same, model) {
        (true, None) => {
            if effort.is_some() {
                sets("effort", effort);
            }
        }
        // The plan's effort is for the plan's model: another model starts on the effort picked, or its own.
        (true, model) => {
            let plans = planned.effort.clone().filter(|_| model == planned.model);
            sets("model", model);
            sets("effort", effort.or(plans));
        }
        // Nor for another agent than the plan's reviewer.
        (false, model) => {
            sets("agentId", Some(picked.agent_id.clone()));
            sets("model", model);
            sets("effort", effort);
        }
    }
    step
}

impl Reviews for Called {
    /// Althar's step on its way to the code host: read, settled, and then the Ship goes on.
    fn review(&self, run: Run) -> BoxFuture<'static, Result<(), ActError>> {
        let runs = self.runs();
        Box::pin(async move {
            let Some(Runs(inner)) = runs else {
                return Ok(());
            };
            match inner.reviews(&run, 0, Reviewing::default()).await {
                Ok(_) => Ok(()),
                Err(error) => inner.asks_where_none(&run, (0, 0), error).await,
            }
        })
    }
}

impl Inner {
    /// Starts, or carries on, a round of review. It asks for a place among the agents at work on this computer first, and waits
    /// for one where there is none: after the lead's step, the lead's place is the reviewer's, unless what the lead left running
    /// still runs. Its attempt; none where its run isn't going any more, or has no review.
    pub(super) fn reviews<'a>(
        self: &'a Arc<Self>,
        run: &'a Run,
        round: i64,
        reviewing: Reviewing,
    ) -> BoxFuture<'a, Result<Option<Attempt>, ActError>> {
        Box::pin(async move {
            let steps = run.steps()?;
            let (Some(planned), Some(config)) = (steps.review, steps.review_config) else {
                Runs(self.clone()).conclude(run).await?;
                return Ok(None);
            };
            let Reviewing {
                settled,
                picked,
                resumed,
            } = reviewing;
            let instead = match picked {
                Some(_) => None,
                None => (self.instead_of(run, &planned, StepKind::Review, (false, &[]))).await?,
            };
            let step = step_on((&config, &planned), instead.as_ref(), picked.as_ref());
            let place = match &resumed {
                None => fields! { "how" => "next", "reviewer" => step.clone() },
                Some((lead, _)) => fields! {
                    "how" => RESUME,
                    "lead" => lead_json(lead),
                    "reviewer" => step.clone(),
                },
            };
            let asked = Entering {
                review: true,
                follows: resumed.is_none().then_some(Follows::Lead),
                order: resumed.map_or(Order::Underway, |(_, order)| order),
                ..Entering::first(&run.task)
            };
            let (its, admits, on) = (run.clone(), self.own(), step.clone());
            let admitted = self.write(move |writing| {
                let room = admits.enter(writing, &asked)?;
                let admitting = admits.admitting();
                let at = (StepKind::Review.as_str(), round);
                let Some(attempt) = admitting.admit(writing, &its, at, &on, &fields! {})? else {
                    return Ok(None);
                };
                if room.is_none() {
                    admitting.wait_for_place(writing, &its, &attempt.id, place, None)?;
                }
                Ok(Some((attempt, room)))
            });
            let Some((attempt, room)) = admitted.await? else {
                return Ok(None);
            };
            let Some(_place) = room else {
                self.touch(&run.task).await;
                return Ok(Some(attempt));
            };
            // The plan's reviewer nearly out, where the project waits or asks: held or asked before it starts.
            let at = (StepKind::Review, &attempt, round);
            let plans = picked.is_none() && instead.is_none();
            if !(plans && self.held_low(run, at, &planned, false).await?) {
                let account = picked.and_then(|picked| picked.account_id);
                let account = account.or_else(|| instead.map(|instead| instead.account_id));
                let on = round::Round {
                    round,
                    settled,
                    step: Planned::of(&step).unwrap_or(planned),
                    account_id: account,
                };
                self.review_on(run, &attempt, on).await?;
            }
            Ok(Some(attempt))
        })
    }

    /// A round of review admitted, under way on its reviewer; one that can't start needs the person.
    pub(super) async fn review_on(
        &self,
        run: &Run,
        attempt: &Attempt,
        on: round::Round,
    ) -> Result<(), ActError> {
        if self.changes.nothing_built(&run.task).await {
            return self.read_nothing(run, attempt).await;
        }
        let (round, agent) = (on.round, on.step.agent_id.clone());
        let Err(error) = self.review_round(run, attempt, on).await else {
            return Ok(());
        };
        // Only Althar closing called it off: its step stays as it stands, for the next launch to carry on.
        if error.is_quit() {
            return Ok(());
        }
        let on = On {
            step: StepKind::Review,
            round,
            agent_id: Some(&agent),
        };
        let detail = self.summarized(error);
        let asks = StuckInfo::new(on, "failed_to_start", detail.as_deref());
        self.stuck(run, Some(&attempt.id), asks).await.map(drop)
    }

    /// A report, or a Ship, is in the record by the time its run goes on: where what follows couldn't begin, the run would read
    /// as going on with nothing under way, and nobody could do anything about it. The person is asked, as of a
    /// review that couldn't start. Not where a step is under way: that one goes on, or asks itself; nor as Althar closes.
    pub(in crate::runs) async fn asks_where_none(
        &self,
        run: &Run,
        (round, open): (i64, usize),
        error: ActError,
    ) -> Result<(), ActError> {
        if self.scope.is_closed() {
            return Err(error);
        }
        tracing::warn!(%error, "Could not start what follows in a run");
        let execution = run.execution.clone();
        let under_way = self.read(move |connection| {
            let left = "SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                WHERE n.execution_id = ?1 AND a.ended_at IS NULL LIMIT 1";
            Ok(first(connection, left, [&execution], |_| Ok(()))?.is_some())
        });
        if under_way.await? {
            return Ok(());
        }
        let reviewer = run.steps()?.review;
        let on = On {
            step: StepKind::Review,
            round,
            agent_id: reviewer.as_ref().map(|one| one.agent_id.as_str()),
        };
        let detail = self.summarized(error.into());
        let asks = StuckInfo::new(on, "failed_to_start", detail.as_deref());
        let asks = asks.with("open", open as i64);
        self.stuck(run, None, asks).await.map(drop)
    }

    /// Nothing of the task's own is on its branch: no review runs, and its thread says so rather than the line vanishing.
    async fn read_nothing(&self, run: &Run, attempt: &Attempt) -> Result<(), ActError> {
        let (of, attempt) = (run.clone(), attempt.clone());
        let ending = self.write(move |writing| {
            let cut = Move {
                to: NodeAttemptState::Cancelled,
                set: set!("node_attempts";
                    "output" => fields! { "nothingBuilt" => true }.text(),
                    "ended_at" => writing.timestamp()?,
                ),
                by: "Runs.reviewOn",
            };
            move_attempt(writing, &attempt.id, cut)?;
            let state = NodeAttemptState::Cancelled.as_str().to_owned();
            writing.change(&attempt.node, &set!("nodes"; "state" => state))?;
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => "The review didn’t run: the branch has nothing built yet.",
            );
            of.say(writing, &said)
        });
        ending.await?;
        self.finish(run).await.map(drop)
    }
}
