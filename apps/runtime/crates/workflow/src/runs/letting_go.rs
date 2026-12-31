//! What a call the person answers ends (`carryOn`, packages/runtime/src/workflow/runs/recovery.ts): a run's own publishing, tried
//! again or gone on without; a round of work given up, whose task goes back where it was (ADR-034); and a plan's work given up,
//! its task theirs with what it committed.

use althar_domain::{AggregateType, NodeAttemptState, RunState};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{Writing, fields, set};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::answering::Answering;
use super::carrying::{Picked, StepAnswer};
use super::quiet::{Back, Why, back_where_it_was, round_of};
use super::record::Run;
use super::reviewing::NO_REPORT;
use super::service::{Inner, Runs};
use super::steps::is_open;
use super::stuck_info::StepKind;

/// What a tool is told of a task whose lead is still at work.
const AT_WORK: &str = "Its lead is still at work, so the task isn’t finished: the pull request opens when the lead’s work is done.";

/// Where a round of work started, as its first step keeps it; none for a run of a plan.
pub(super) fn round_start(
    connection: &Connection,
    run: &Run,
) -> Result<Option<(Back, Json)>, ReadError> {
    if run.plan.is_some() {
        return Ok(None);
    }
    let input = "SELECT a.input FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      WHERE n.execution_id = ?1 AND n.node_key = 'implement' ORDER BY a.admitted_at, a.rowid LIMIT 1";
    let input: Option<String> = first(connection, input, [&run.execution], |row| row.get(0))?;
    Ok(input.as_deref().and_then(round_of))
}

/// Ends an attempt as `actor` said; false where it ended meanwhile, or was cut short with its run. A call of no attempt has
/// none to end. A hand-over that ends it records first what its agent `missed`, by Althar, so only one that went through does.
pub(super) fn ends_attempt(
    writing: &Writing<'_>,
    (run, actor): (&Run, &str),
    attempt: Option<&str>,
    (to, output): (NodeAttemptState, Json),
    missed: Option<(&str, Json)>,
) -> Result<bool, ActError> {
    let Some(attempt) = attempt else {
        return Ok(true);
    };
    let open = writing.read(|connection| is_open(connection, attempt).map_err(ActError::from))?;
    if !open || !run.reads_going(writing)? {
        return Ok(false);
    }
    // One held for a limit ends with its hold.
    let ends = Move {
        to,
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
        writing.change(&node, &set!("nodes"; "state" => to.as_str().to_owned()))?;
    }
    let of = (AggregateType::NodeAttempt, attempt, revision);
    let kind = match to {
        NodeAttemptState::Failed => "node_attempt.failed",
        _ => "node_attempt.cancelled",
    };
    if let Some((system, missed)) = missed {
        run.record(writing, system, of, (NO_REPORT, missed))?;
    }
    run.record(writing, actor, of, (kind, output))?;
    Ok(true)
}

impl Runs {
    /// The run's own publishing tried again, by Althar itself.
    pub(super) async fn publishes_again(
        &self,
        run: &Run,
        attempt: Option<&str>,
    ) -> Result<(), ActError> {
        let inner = &self.0;
        inner
            .while_lead_rests(&run.task, &StepAnswer::Retry(Picked::default()))
            .await?;
        let (of, attempt) = (run.clone(), attempt.map(str::to_owned));
        let system = inner.instance.system_id.clone();
        let ended = inner.write(move |writing| {
            let ends = (NodeAttemptState::Failed, fields! { "again" => true });
            ends_attempt(writing, (&of, &system), attempt.as_deref(), ends, None)
        });
        match ended.await? {
            true => Box::pin(self.conclude(run)).await,
            false => Ok(()),
        }
    }

    /// The run's own publishing, as the person answered its call: gone on without, the task is ready on its branch; else it is
    /// tried again.
    pub(super) async fn publishing_answered(
        &self,
        run: &Run,
        attempt: Option<&str>,
        answering: &Answering,
        answer: &StepAnswer,
    ) -> Result<(), ActError> {
        let inner = &self.0;
        let goes_on = *answer == StepAnswer::Abandon;
        inner.while_lead_rests(&run.task, answer).await?;
        // Before its attempt ends: where it can't be held, the call is open again.
        if goes_on {
            inner.holds_past_step(run).await?;
        }
        let (of, attempt) = (run.clone(), attempt.map(str::to_owned));
        let actor = answering.envelope.actor_id.clone();
        let system = inner.instance.system_id.clone();
        let ended = inner.write(move |writing| {
            let ends = match goes_on {
                true => (NodeAttemptState::Cancelled, fields! { "skipped" => true }),
                false => (NodeAttemptState::Failed, fields! { "again" => true }),
            };
            if !ends_attempt(writing, (&of, &actor), attempt.as_deref(), ends, None)? {
                return Ok(false);
            }
            if goes_on {
                let said = content!(Notice;
                    "source" => "runtime",
                    "severity" => "info",
                    "title" => "Gone on without opening the pull request: the task is ready on its branch.",
                );
                of.say(writing, &said)?;
                of.ends(writing, &system, RunState::Succeeded)?;
            }
            Ok(true)
        });
        match (ended.await?, goes_on) {
            (false, _) => Ok(()),
            (true, false) => Box::pin(self.conclude(run)).await,
            (true, true) => {
                inner.changes.rests(&run.task).await;
                inner.touched(run).await
            }
        }
    }
}

impl Inner {
    /// Refuses an answer about a pull request that couldn't open while its task's lead is at work: going on without it would
    /// finish a task whose work hasn't stopped, and trying again would send it half done. A Ship has what it sends in its run,
    /// so it is tried again all the same.
    pub(super) async fn while_lead_rests(
        &self,
        task_id: &str,
        answer: &StepAnswer,
    ) -> Result<(), ActError> {
        if *answer != StepAnswer::Abandon {
            let task = task_id.to_owned();
            let ships = self.read(move |connection| {
                let ships = "SELECT 1 FROM runs WHERE task_id = ?1 AND state = 'running'
                  AND json_type(parameters, '$.ships') IS NOT NULL LIMIT 1";
                first(connection, ships, [&task], |_| Ok(()))
            });
            if ships.await?.is_some() {
                return Ok(());
            }
        }
        match self.changes.is_at_work(task_id).await? {
            false => Ok(()),
            true => Err(ActError::Read(ReadError::Refused {
                by: "ToolRefused",
                words: AT_WORK.to_owned(),
            })),
        }
    }

    /// The step given up as `actor` said. A round of work after the plan, given up while it is worked on, leaves the task where it was before it (ADR-034), what
    /// it committed staying; else its run is given up with it, and its task waits on the person.
    pub(super) async fn gives_up(
        &self,
        run: &Run,
        attempt: Option<&str>,
        (step, actor): (StepKind, &str),
    ) -> Result<(), ActError> {
        let of = run.clone();
        let round = self.read(move |connection| match step {
            StepKind::Implement => round_start(connection, &of),
            _ => Ok(None),
        });
        let round = match round.await? {
            None => None,
            Some((back, start)) => {
                let committed = self.changes.committed_since(&run.task, &start).await?;
                Some((back, Why::GivenUp { committed }))
            }
        };
        let is_round = round.is_some();
        let (of, attempt) = (run.clone(), attempt.map(str::to_owned));
        let (system, actor) = (self.instance.system_id.clone(), actor.to_owned());
        let given_up = self.write(move |writing| {
            let ends = (NodeAttemptState::Cancelled, fields! { "abandoned" => true });
            if !ends_attempt(writing, (&of, &actor), attempt.as_deref(), ends, None)? {
                return Ok(None);
            }
            let settled = match round {
                Some(round) => back_where_it_was(writing, (&of, &system), round)?,
                None => {
                    of.ends(writing, &system, RunState::Cancelled)?;
                    touch_card(writing, &of.task)?;
                    false
                }
            };
            Ok(Some(settled))
        });
        match given_up.await? {
            None => Ok(()),
            Some(settled) if is_round => self.back(run, settled).await,
            Some(_) => {
                self.changes.rests(&run.task).await;
                Ok(())
            }
        }
    }
}
