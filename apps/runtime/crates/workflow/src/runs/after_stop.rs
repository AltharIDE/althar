//! A run its task's stop suspended, carried on (`resume`, packages/runtime/src/workflow/runs/recovery.ts;
//! docs/architecture/05, "Task and run lifecycle"): it runs again, on an attempt of its own, from the step stopping cut short.
//! The lead's step runs again on the lead given, or its last, told to carry on; publishing is tried again. Stopped between two
//! steps, the lead carries its own on. A review that was cut short starts its round again, on the reviewer it ran on.

use std::sync::Arc;

use althar_domain::{AggregateType, RunState, kinds};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::runs::move_run;
use althar_record::{Envelope, Fact, Writing, fields, set};
use althar_rt_place::policy::questions::Answered;
use althar_rt_read::standing::line::queue::Order;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};
use futures_util::future::BoxFuture;

use super::admission::Attempt;
use super::carrying::{Carrying, Picked, StepAnswer};
use super::leading::Onto;
use super::record::{Planned, Run, implement_of, steps_of};
use super::service::{Inner, Runs};
use super::stuck_info::{On, StepKind, StuckInfo};
use crate::busy::{Entering, Hold, person_said};

/// How a lead's step that waits for a place is started, as it is carried on.
pub(super) const RESUME: &str = "resume";

/// An attempt at a step, as a stop left it.
#[derive(Clone, Debug)]
struct Left {
    step: String,
    iteration: i64,
    config: String,
    input: String,
    attempt: String,
    output: Option<String>,
    /// The agent it ran on, where it started one, as a step handed to another keeps its node's first.
    ran_on: Option<Picked>,
}

/// A task's last run, suspended, with where it stopped.
#[derive(Clone, Debug)]
struct Suspended {
    run: String,
    project: String,
    /// The attempt stopping cut short; none where it stopped between two steps.
    cut: Option<Left>,
    /// The lead's latest, whichever step it was on.
    own: Option<Left>,
}

const LEFT: &str = "SELECT n.node_key, n.iteration, n.config, a.input, a.id, a.output, a.state, s.agent_id, s.model FROM node_attempts a
    JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
    LEFT JOIN provider_sessions s ON s.id = a.provider_session_id";

fn suspended(connection: &Connection, task_id: &str) -> Result<Option<Suspended>, ReadError> {
    let last = "SELECT id, project_id, state FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1";
    let last: Option<(String, String, String)> = first(connection, last, [task_id], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })?;
    let Some((run, project, _)) = last.filter(|(_, _, state)| state == "suspended") else {
        return Ok(None);
    };
    let latest = |which: &str| {
        let latest = format!(
            "{LEFT} WHERE e.run_id = ?1 {which} ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1"
        );
        first(connection, &latest, [&run], |row| {
            let (ran_on, model): (Option<String>, Option<String>) = (row.get(7)?, row.get(8)?);
            let left = Left {
                step: row.get(0)?,
                iteration: row.get(1)?,
                config: row.get(2)?,
                input: row.get(3)?,
                attempt: row.get(4)?,
                output: row.get(5)?,
                ran_on: ran_on.map(|agent_id| Picked {
                    agent_id,
                    model,
                    ..Picked::default()
                }),
            };
            Ok((left, row.get::<_, String>(6)?))
        })
    };
    let stopped = |left: &Left| {
        let output = left
            .output
            .as_deref()
            .and_then(|output| Json::parse(output).ok());
        output.is_some_and(|output| output.get("stopped") == Some(&Json::Bool(true)))
    };
    let cut = latest("")?.filter(|(left, state)| state == "cancelled" && stopped(left));
    let own = latest("AND n.node_key IN ('implement', 'settle')")?;
    Ok(Some(Suspended {
        project,
        cut: cut.map(|(left, _)| left),
        own: own.map(|(left, _)| left),
        run,
    }))
}

/// The questions whose answers are kept on the task's threads while there is no place to tell them, oldest first.
fn kept_answers(connection: &Connection, task_id: &str) -> Result<Vec<String>, ReadError> {
    let kept = "SELECT id FROM attention_requests WHERE task_id = ?1 AND kind = 'question' AND state = 'answered'
        AND json_extract(payload, '$.waitsForPlace') IS NOT NULL ORDER BY answered_at";
    rows(connection, kept, [task_id], |row| row.get(0))
}

pub(super) fn lead_json(lead: &Planned) -> Json {
    fields! {
        "agentId" => &lead.agent_id,
        "model" => lead.model.clone(),
        "effort" => lead.effort.clone(),
    }
}

/// Who a step that waited is carried on with, as its wait kept them.
pub(super) fn lead_kept(place: &Json) -> Option<Planned> {
    Planned::of(place.get("lead")?)
}

/// A step as its node kept it, read again.
fn read_again(kept: &str) -> Result<Json, ActError> {
    let kept = Json::parse(kept).map_err(|error| ReadError::unreadable("a run’s step", error));
    Ok(kept?)
}

impl Runs {
    /// Carries on the run a stop suspended, on the `lead` the person picked, else its last (`Tasks.resume`), where the task is
    /// one to carry on still. Its run runs again, its step admitted, one thing at a time with its stopping, whose agents have
    /// gone by then; what follows, its lead starting or its work going up, is a stop's to cut short again.
    pub async fn resume(
        &self,
        said: Envelope,
        task_id: &str,
        lead: Option<Planned>,
    ) -> Result<(), ActError> {
        let resumed: BoxFuture<'_, _> = Box::pin(self.runs_on(said.clone(), task_id, lead));
        let Err(error) = resumed.await else {
            return Ok(());
        };
        if !self.0.scope.is_closed()
            && let Err(error) = self.0.stopped_still(task_id, said).await
        {
            tracing::warn!(%error, "Could not stop a run again whose step couldn’t begin");
        }
        Err(error)
    }

    /// As `resume`, its run left running where what follows couldn't begin.
    async fn runs_on(
        &self,
        said: Envelope,
        task_id: &str,
        lead: Option<Planned>,
    ) -> Result<(), ActError> {
        let readying: BoxFuture<'_, _> = Box::pin(self.0.readies(&said, task_id, lead));
        let course = self.0.checkouts.course();
        let Some(ready) = course.carry_on(task_id, readying).await? else {
            return Ok(());
        };
        let (inner, run) = (&self.0, &ready.run);
        match ready.goes {
            Goes::Waits => inner.busy.wake(),
            Goes::Leads {
                attempt,
                on,
                _place,
            } => {
                let lead = (&ready.lead, said, false);
                let leading: BoxFuture<'_, _> =
                    Box::pin(inner.leads_again(run, &attempt, on, lead));
                leading.await?;
            }
            Goes::Reviews { round, reviewer } => {
                // Its round again, on its reviewer, once it has a place.
                let again = (reviewer, ready.lead.clone());
                inner.reviews_again(run, round, again).await?;
                let reading: BoxFuture<'_, _> = Box::pin(inner.reads_meanwhile(run, &ready.lead));
                reading.await?;
            }
            Goes::Publishes => {
                let publishing: BoxFuture<'_, Result<(), ActError>> = match run.steps()?.ships {
                    true => Box::pin(async {
                        inner.changes.carry_ship_on(run).await;
                        Ok(())
                    }),
                    false => Box::pin(self.conclude(run)),
                };
                publishing.await?;
                let reading: BoxFuture<'_, _> = Box::pin(inner.reads_meanwhile(run, &ready.lead));
                reading.await?;
            }
        }
        inner.touched(run).await
    }
}

/// A stopped task's run, running again, and what goes on from there.
struct Ready {
    run: Run,
    lead: Planned,
    goes: Goes,
}

/// What a run carried on goes on with.
enum Goes {
    /// Its lead's step has a place, which is held until its lead is on it.
    Leads {
        attempt: Attempt,
        on: (StepKind, i64),
        _place: Hold,
    },
    /// Its lead's step waits for one.
    Waits,
    /// The round of review it was cut short in, on who read it.
    Reviews {
        round: i64,
        reviewer: Picked,
    },
    Publishes,
}

/// A review cut short, as it goes on: on the agent it ran on, or, where none had started, its step's.
fn reviews_cut(cut: Left) -> Result<Goes, ActError> {
    let config = read_again(&cut.config)?;
    let its = Planned::of(&config).map(|its| Picked {
        agent_id: its.agent_id,
        model: its.model,
        ..Picked::default()
    });
    let Some(reviewer) = cut.ran_on.or(its) else {
        return Err(ReadError::unreadable("a run’s review", "no agent").into());
    };
    Ok(Goes::Reviews {
        round: cut.iteration,
        reviewer,
    })
}

impl Inner {
    /// Has a stopped task's run run again, up to its step admitted. None where there is nothing to carry on.
    async fn readies(
        &self,
        said: &Envelope,
        task_id: &str,
        lead: Option<Planned>,
    ) -> Result<Option<Ready>, ActError> {
        let Some((mut left, next, empty)) = self.where_next(task_id).await? else {
            return Ok(None);
        };
        let Some(run) = self.runs_again(said, task_id, &left).await? else {
            return Ok(None);
        };
        // An answer kept for a place when the task stopped is the lead's to read as it carries on, as anything said meanwhile.
        self.tells_kept(&run).await?;
        // An answer the step still waited to start with is its lead's too: what they said, and who they picked.
        let picked = match &left.cut {
            Some(cut) => {
                self.keeps_words(&run, &cut.attempt, cut.output.as_deref())
                    .await
            }
            None => None,
        };
        let lead = match lead.or(picked) {
            Some(lead) => lead,
            None => self.last_lead(&run).await?,
        };
        if empty {
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => "The review waits: the branch has nothing built yet. Its lead carries on with the work.",
            );
            self.say(&run, said).await?;
        }
        let goes = match next {
            StepKind::Publish => Some(Goes::Publishes),
            StepKind::Review => left.cut.take().map(reviews_cut).transpose()?,
            _ => {
                let own = left.cut.take().filter(|_| !empty).or(left.own);
                self.admits_again(&run, (next, own), &lead).await?
            }
        };
        Ok(goes.map(|goes| Ready { run, lead, goes }))
    }

    /// Where a task's stopped run carries on from, none where it isn't one, and whether a review it was cut short in had
    /// nothing to read: a review on a branch with nothing built isn't carried on, its lead does the work instead.
    async fn where_next(
        &self,
        task_id: &str,
    ) -> Result<Option<(Suspended, StepKind, bool)>, ActError> {
        let task = task_id.to_owned();
        let left = self.read(move |connection| suspended(connection, &task));
        let Some(left) = left.await? else {
            return Ok(None);
        };
        let step = (left.cut.as_ref()).and_then(|cut| StepKind::of(&cut.step));
        let empty = step == Some(StepKind::Review) && self.changes.nothing_built(task_id).await;
        let next = match step {
            Some(step) if !empty => step,
            _ => (left.own.as_ref())
                .and_then(|own| StepKind::of(&own.step))
                .unwrap_or(StepKind::Implement),
        };
        Ok(Some((left, next, empty)))
    }

    /// The run runs again, on a new attempt at it: the one stopping interrupted stays as it ended. None where its task is over,
    /// or it isn't suspended any more.
    async fn runs_again(
        &self,
        said: &Envelope,
        task_id: &str,
        left: &Suspended,
    ) -> Result<Option<Run>, ActError> {
        let (left, task, said) = (left.clone(), task_id.to_owned(), said.clone());
        let (instance, launch) = (self.instance.clone(), self.launch_id.clone());
        let again = move |writing: &Writing<'_>| {
            let (state, over, attempts) = writing.read(|connection| {
                let state = "SELECT state FROM runs WHERE id = ?1";
                let state: Option<String> =
                    first(connection, state, [&left.run], |row| row.get(0))?;
                let of = "SELECT state FROM tasks WHERE id = ?1";
                let of: Option<String> = first(connection, of, [&task], |row| row.get(0))?;
                let attempts = "SELECT max(attempt_number) FROM run_attempts WHERE run_id = ?1";
                let attempts: Option<Option<i64>> =
                    first(connection, attempts, [&left.run], |row| row.get(0))?;
                let over = !matches!(of.as_deref(), Some("open" | "draft"));
                Ok::<_, ActError>((state, over, attempts.flatten().unwrap_or_default()))
            })?;
            if state.as_deref() != Some("suspended") || over {
                return Ok(());
            }
            writing.insert(&set!("run_attempts";
                "id" => writing.id::<kinds::RunAttempt>()?,
                "project_id" => left.project.clone(),
                "run_id" => left.run.clone(),
                "attempt_number" => attempts + 1,
                "device_id" => instance.device_id.clone(),
                "controller_generation" => 1,
                "controller_instance_id" => launch,
                "state" => "active".to_owned(),
                "started_at" => writing.timestamp()?,
            ))?;
            let runs = Move {
                to: RunState::Running,
                set: set!("runs";),
                by: "runRecovery.resume",
            };
            let revision = move_run(writing, &left.run, runs)?;
            writing.record(&Fact {
                project_id: Some(&left.project),
                aggregate_type: AggregateType::Run,
                aggregate_id: &left.run,
                revision,
                kind: "run.resumed",
                payload: fields! {},
                actor_id: &said.actor_id,
                command_id: Some(&said.command_id),
            })?;
            Ok(())
        };
        self.write(again).await?;
        self.current(task_id).await
    }

    /// A run carried on whose step couldn't begin is stopped as it was, or it would read as going on with nothing under way, and
    /// couldn't be carried on again. Not where a step is under way: that one goes on, or asks the person itself.
    async fn stopped_still(&self, task_id: &str, said: Envelope) -> Result<(), ActError> {
        let Some(run) = self.current(task_id).await? else {
            return Ok(());
        };
        self.write(move |writing| {
            let under_way = writing.read(|connection| {
                let left = "SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                    WHERE n.execution_id = ?1 AND a.ended_at IS NULL LIMIT 1";
                first(connection, left, [&run.execution], |_| Ok(())).map_err(ActError::from)
            })?;
            if under_way.is_some() || !run.reads_going(writing)? {
                return Ok(());
            }
            let interrupted = set!("run_attempts";
                "state" => "interrupted".to_owned(),
                "ended_at" => writing.timestamp()?,
            );
            writing.change(&run.attempt, &interrupted)?;
            let suspended = Move {
                to: RunState::Suspended,
                set: set!("runs";),
                by: "runRecovery.resume",
            };
            let revision = move_run(writing, &run.id, suspended)?;
            writing.record(&Fact {
                project_id: Some(&run.project),
                aggregate_type: AggregateType::Run,
                aggregate_id: &run.id,
                revision,
                kind: "run.suspended",
                payload: fields! { "why" => "stopped" },
                actor_id: &said.actor_id,
                command_id: Some(&said.command_id),
            })?;
            touch_card(writing, &run.task)
        })
        .await
    }

    /// Tells the task's agents the answers kept until there was a place for one.
    async fn tells_kept(&self, run: &Run) -> Result<(), ActError> {
        let task = run.task.clone();
        let kept = self.read(move |connection| kept_answers(connection, &task));
        let questions = self.sessions.questions();
        for id in kept.await? {
            let Answered::ToTell(mut told) = questions.tell(&id).await? else {
                continue;
            };
            let body = std::mem::take(&mut told.body);
            let message = self.earlier_answer(&id, &told.thread_id, &body);
            let telling = async { self.sessions.send(message).await.map(drop) };
            questions.tells(&id, *told, telling, |_| false).await?;
        }
        Ok(())
    }

    /// The lead's step admitted again: the one cut short, else the lead's latest, else its first. It takes a place among the agents at
    /// work on this computer, at once as the person carried it on, or waits for one.
    async fn admits_again(
        &self,
        run: &Run,
        (step, own): (StepKind, Option<Left>),
        lead: &Planned,
    ) -> Result<Option<Goes>, ActError> {
        let (config, input) = match &own {
            Some(own) => (read_again(&own.config)?, read_again(&own.input)?),
            None => {
                let steps = steps_of(&read_again(&run.parameters)?);
                (
                    implement_of(&steps).cloned().unwrap_or_else(|| fields! {}),
                    fields! {},
                )
            }
        };
        let iteration = own.map_or(0, |own| own.iteration);
        let (its, admits) = (run.clone(), self.own());
        let place = fields! { "how" => RESUME, "lead" => lead_json(lead) };
        let admitted = self.write(move |writing| {
            let asked = Entering {
                order: Order::Person,
                ..Entering::first(&its.task)
            };
            let room = admits.enter(writing, &asked)?;
            let (admitting, at) = (admits.admitting(), (step.as_str(), iteration));
            let Some(attempt) = admitting.admit(writing, &its, at, &config, &input)? else {
                return Ok(None);
            };
            if room.is_none() {
                admitting.wait_for_place(writing, &its, &attempt.id, place, None)?;
            }
            Ok(Some((attempt, room)))
        });
        Ok(admitted.await?.map(|(attempt, room)| match room {
            Some(_place) => Goes::Leads {
                attempt,
                on: (step, iteration),
                _place,
            },
            None => Goes::Waits,
        }))
    }

    /// The lead's step a resume carries on, on the lead given, told to carry on, by the person's press or by Althar `itself`;
    /// one that can't start leaves it needing the person, as when a plan starts.
    pub(super) async fn leads_again(
        self: &Arc<Self>,
        run: &Run,
        attempt: &Attempt,
        (step, round): (StepKind, i64),
        (lead, said, itself): (&Planned, Envelope, bool),
    ) -> Result<(), ActError> {
        let on = On {
            step,
            round,
            agent_id: Some(&lead.agent_id),
        };
        let info = StuckInfo::new(on, "restarted", None);
        let again = StepAnswer::Retry(Picked {
            agent_id: lead.agent_id.clone(),
            ..Picked::default()
        });
        let carrying = Carrying {
            model: Some(lead.model.clone()),
            effort: Some(lead.effort.clone()),
            itself,
            ..Carrying::of(again, said, None)
        };
        let carried = self.carries_on(run, Some(&attempt.id), &info, carrying);
        let Err(error) = carried.await else {
            return Ok(());
        };
        // Only Althar closing called it off: its step stays as it stands, for the next launch to carry on.
        if error.is_quit() {
            return Ok(());
        }
        let detail = self.summarized(error);
        let asks = StuckInfo::new(on, "failed_to_start", detail.as_deref());
        self.stuck(run, Some(&attempt.id), asks).await.map(drop)
    }

    /// Beside publishing, what the person said is read now: the lead starts for it, unless the task was stopped again meanwhile.
    async fn reads_meanwhile(&self, run: &Run, lead: &Planned) -> Result<(), ActError> {
        let its = run.clone();
        let said = self.read(move |connection| {
            let stopped = "SELECT 1 FROM runs WHERE id = ?1 AND state = 'suspended'";
            let stopped = first(connection, stopped, [&its.id], |_| Ok(()))?.is_some();
            Ok(!stopped && person_said(connection, &its.thread)?)
        });
        if !said.await? || self.sessions.summary(&run.thread).is_some() {
            return Ok(());
        }
        let onto = Onto {
            agent_id: lead.agent_id.clone(),
            model: lead.model.clone(),
            effort: lead.effort.clone(),
            ..Onto::default()
        };
        if let Err(error) = self.lead_on(run, Some(onto)).await {
            tracing::warn!(error = ?error, "Could not start a lead for what the person said");
        }
        Ok(())
    }
}
