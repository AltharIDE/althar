//! A step's agent that ended its turn without its report after it was reminded (`noReport` and `takerFor`,
//! packages/runtime/src/workflow/runs/runs.ts). The record notes which model it was, and the step goes to the best model free
//! on its own: the thread says who failed and who takes it over, and the new agent starts briefed with the thread so far, as
//! for any handover. Handed on for this once already in the step's round, so it can't go round, or with no other model free, it
//! needs the person; and so does one whose task was settled meanwhile.

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{fields, set};
use althar_rt_place::agents::accounts::limits::words::no_report_words;
use althar_rt_place::agents::accounts::limits::{Choice, Ranking, Takeover};
use althar_rt_sessions::sessions::switching::HandedOn;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::super::capacity::{OnStep, on_worker, out_step, planned_of};
use super::super::carrying::{Carrying, Picked, StepAnswer};
use super::super::record::Planned;
use super::super::reviewing::NO_REPORT;
use super::super::service::Runs;
use super::super::steps::is_open;
use super::super::stuck_info::StepKind;
use super::reads::RanIn;

fn handed_before(connection: &Connection, node: &str) -> Result<bool, ReadError> {
    let handed = first(
        connection,
        "SELECT 1 FROM record_events WHERE aggregate_type = 'node_attempt'
              AND aggregate_id IN (SELECT id FROM node_attempts WHERE node_id = ?1)
              AND type = ?2 AND json_extract(payload, '$.handedTo') IS NOT NULL LIMIT 1",
        [node, NO_REPORT],
        |_| Ok(()),
    )?;
    Ok(handed.is_some())
}

/// A task settled meanwhile, its change merged as its lead worked on, has nothing left to hand on: its lead stops as it does.
fn is_settled(connection: &Connection, task: &str) -> Result<bool, ReadError> {
    let settled = "SELECT 1 FROM tasks WHERE id = ?1 AND settled_at IS NOT NULL";
    Ok(first(connection, settled, [task], |_| Ok(()))?.is_some())
}

impl Runs {
    /// A step whose agent couldn't be told to go on needs the person, with why.
    pub(super) async fn no_report_where_untold(
        &self,
        on: &OnStep,
        agent_id: Option<&str>,
        told: Result<(), ActError>,
    ) -> Result<(), ActError> {
        let Err(error) = told else {
            return Ok(());
        };
        let detail = self.0.summarized(error.into());
        let asks = on.asks(agent_id, "no_report", detail.as_deref());
        let asked = self.0.stuck(&on.run, Some(&on.attempt.id), asks);
        asked.await.map(drop)
    }

    /// The best model to hand a step on to, by the rules a usage limit hands one on by: another agent, as the trouble is most
    /// often its agent's session rather than its model, with room and on a plan, a review away from the lead's maker where it
    /// can be, the person's models before others. None where no other agent is free.
    async fn taker_for(
        &self,
        on: &OnStep,
        failed: Choice<'_>,
    ) -> Result<Option<Takeover>, ActError> {
        let limits = self.0.limits();
        let steps = on.run.steps()?;
        let planned = planned_of(&steps, on.step);
        let other = self.0.other_step_of(&on.run, &steps, on.step).await?;
        // One standing in on another model than the step's own: the step's own model comes first, its own lead included.
        let own = match planned {
            Some(planned) if planned.model.is_some() && failed.model.is_some() => {
                !limits.same_model(planned.choice(), failed).await?
            }
            _ => false,
        };
        let planned = planned.map(Planned::choice);
        let besides = [failed.agent_id.to_owned()];
        let worker = self.0.worker_choice(&on.run, on.step).await?;
        let accepts = on_worker(worker.as_ref(), &[]);
        let ranking = Ranking {
            besides: &besides,
            accepts: accepts.as_deref(),
            project_id: Some(&on.run.project),
            from: if own { planned } else { Some(failed) },
            planned,
            other: other.as_ref().map(Planned::choice),
            reviewing: on.step == StepKind::Review && other.is_some(),
            ..Ranking::default()
        };
        limits.free(ranking).await
    }

    pub(super) async fn no_report(
        &self,
        on: &OnStep,
        mut output: Json,
        (ran, last): (Option<RanIn>, Option<String>),
        detail: Option<String>,
    ) -> Result<(), ActError> {
        let inner = &self.0;
        let asked = on.asks(last.as_deref(), "no_report", detail.as_deref());
        let model = (ran.as_ref()).and_then(|ran| {
            let model = ran.turn_model.as_ref().or(ran.session_model.as_ref());
            model.cloned()
        });
        let agent_id = ran.map(|ran| ran.agent_id).or(last);
        let (node, task) = (on.attempt.node.clone(), on.run.task.clone());
        let read = inner.read(move |connection| {
            Ok((
                handed_before(connection, &node)?,
                is_settled(connection, &task)?,
            ))
        });
        let (before, settled) = read.await?;
        let failed = agent_id.as_deref().map(|agent_id| Choice {
            agent_id,
            model: model.as_deref(),
        });
        let next = match failed {
            Some(failed) if !before && !settled => {
                self.taker_for(on, failed).await.unwrap_or_else(|error| {
                    tracing::warn!(%error, "Could not find who takes a step over");
                    None
                })
            }
            _ => None,
        };
        let missed = agent_id.as_ref().map(|agent_id| {
            fields! {
                "agentId" => agent_id,
                "model" => model.clone(),
                "step" => on.step.as_str(),
                "handedTo" => next.as_ref().map(|next| next.agent_id.clone()),
                "handedModel" => next.as_ref().and_then(|next| next.model.clone()),
            }
        });
        // A review handed on ends its attempt, and what was missed is kept with that end, as only a hand-over that ended it went
        // through. A lead's step goes on in its attempt, so it is kept here.
        let ending = next.is_some() && !matches!(on.step, StepKind::Implement | StepKind::Settle);
        let (missed, with_end) = match ending {
            true => (None, missed),
            false => (missed, None),
        };
        let said = match (&failed, &next) {
            (Some(failed), Some(next)) => {
                let limits = inner.limits();
                let from = limits.named(failed.agent_id, failed.model, None).await?;
                let to = limits.named(&next.agent_id, next.model.as_deref(), None);
                let to = to.await?;
                let step = out_step(on.step);
                no_report_words(from.who(), to.who(), step, detail.as_deref())
            }
            _ => String::new(),
        };
        output.set_before("reminded", true, &[]);
        output.set_before("missed", true, &[]);
        let (run, attempt) = (on.run.clone(), on.attempt.id.clone());
        let system = inner.instance.system_id.clone();
        // Finding who takes it over took a while: the step may have reported meanwhile, which stands, and nothing is handed on.
        // Read last before it is handed on, so what carries it on finds it as it was here.
        let at_work = inner.write(move |writing| {
            let open =
                writing.read(|connection| is_open(connection, &attempt).map_err(ActError::from))?;
            let Some(missed) = missed.filter(|_| open) else {
                return Ok(open);
            };
            let missing = set!("node_attempts"; "output" => output.text());
            let revision = writing.change(&attempt, &missing)?;
            let of = (AggregateType::NodeAttempt, attempt.as_str(), revision);
            run.record(writing, &system, of, (NO_REPORT, missed))?;
            Ok(true)
        });
        if !at_work.await? {
            return Ok(());
        }
        let Some(next) = next else {
            let asks = match before {
                true => asked.with("tried", vec!["handed_on"]),
                false => asked,
            };
            let asked = inner.stuck(&on.run, Some(&on.attempt.id), asks);
            return asked.await.map(drop);
        };
        let onto = Picked {
            agent_id: next.agent_id.clone(),
            account_id: Some(next.account_id),
            ..Picked::default()
        };
        let payload = fields! { "threadId" => &on.run.thread, "noReport" => &on.attempt.id };
        let stalled = HandedOn::Stall {
            attempt_id: Some(on.attempt.id.clone()),
        };
        let carrying = Carrying {
            model: Some(next.model),
            said: Some((said, stalled)),
            missed: with_end,
            itself: true,
            ..Carrying::of(
                StepAnswer::Retry(onto),
                inner.sends_by(payload).await?,
                None,
            )
        };
        let carried = inner.carries_on(&on.run, Some(&on.attempt.id), &asked, carrying);
        let Err(error) = Box::pin(carried).await else {
            return Ok(());
        };
        if error.is_quit() {
            return Ok(());
        }
        let asks = (asked.with("why", "failed_to_start"))
            .with("agentId", next.agent_id)
            .with("detail", inner.summarized(error));
        let asked = inner.stuck(&on.run, Some(&on.attempt.id), asks);
        asked.await.map(drop)
    }
}
