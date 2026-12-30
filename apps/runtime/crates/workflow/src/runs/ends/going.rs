//! A session on a task's thread that ended (`watch`, packages/runtime/src/workflow/runs/runs.ts; `startAgain` and `soonAgain`,
//! recovery.ts, and lostLead.ts there). An agent gone on its own in the middle of a step is started again once, as after a
//! restart (DEV-173); gone again soon after, it needs the person. Outside a step, the lead the person was talking to is
//! started again the same way, and waits: what they said in the turn it was in is held for them, until their next word or
//! their own Try again.

use std::time::Duration;

use althar_kit::clock::iso_of_millis;
use althar_kit::js::date_parse;
use althar_record::fields;
use althar_record::rusqlite::{Connection, Params};
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_store::follow_ups::SessionEnd;
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::super::capacity::{OnStep, last_on};
use super::super::carrying::{Carrying, Picked, StepAnswer};
use super::super::leading::DEFAULT_LEAD;
use super::super::record::{Planned, Run};
use super::super::service::Runs;
use super::super::stuck_info::StepKind;
use super::super::watching::last_agent;
use super::reads::asking;

/// How long a step Althar carried on by itself is given to show life before going again counts as going soon after.
const RESTART_GRACE: Duration = Duration::from_secs(5 * 60);

/// The line that says an agent was started again, keyed so it isn't done twice.
fn started_again(key: &str) -> Content {
    content! { Notice;
        "source" => "runtime",
        "severity" => "info",
        "title" => "Started again after its agent stopped on its own.",
        "startedAgain" => key,
    }
}

/// When a thread last said its agent was started again, under this key; and the end of the while it is given since.
fn given_until(
    connection: &Connection,
    thread_id: &str,
    key: &str,
) -> Result<Option<String>, ReadError> {
    let carried: Option<String> = first(
        connection,
        "SELECT created_at FROM thread_items WHERE thread_id = ?1 AND kind = 'notice'
          AND json_extract(content, '$.startedAgain') = ?2 ORDER BY sequence DESC LIMIT 1",
        [thread_id, key],
        |row| row.get(0),
    )?;
    let until = carried.and_then(|at| date_parse(&at));
    Ok(until.map(|at| iso_of_millis(at + RESTART_GRACE.as_millis() as i64)))
}

fn shows(connection: &Connection, sql: &str, given: impl Params) -> Result<bool, ReadError> {
    Ok(first(connection, sql, given, |_| Ok(()))?.is_some())
}

/// Whether a step Althar started again stopped again soon after: nothing of the task's thread or its review's came a while
/// after the line that said so.
fn soon_again(connection: &Connection, run: &Run, key: &str) -> Result<bool, ReadError> {
    let Some(until) = given_until(connection, &run.thread, key)? else {
        return Ok(false);
    };
    let alive = "SELECT 1 FROM thread_items i JOIN threads t ON t.id = i.thread_id
            WHERE t.task_id = ?1 AND (t.kind = 'task' OR (t.kind = 'step' AND t.node_key = 'review'))
              AND i.created_at >= ?2 LIMIT 1";
    Ok(!shows(connection, alive, [&run.task, &until])?)
}

/// The project of a task whose lead went in the middle of a turn on the person's own words, and is to be started again: not
/// where it went between turns, as no work was lost; the task isn't open; the turn was on what Althar told it, which carries
/// on its own way; it asked the person something; or it went soon after Althar last started it again so.
fn lost_in_turn(
    connection: &Connection,
    (thread_id, session_id): (&str, &str),
    key: &str,
) -> Result<Option<String>, ReadError> {
    let project = "SELECT t.project_id FROM threads t JOIN tasks k ON k.id = t.task_id
      WHERE t.id = ?1 AND t.kind = 'task' AND k.state = 'open'";
    let Some(project) = first(connection, project, [thread_id], |row| row.get(0))? else {
        return Ok(None);
    };
    let last = "SELECT id, coalesce(provider_session_id = ?2 AND state = 'failed' AND error_class = 'agent_exited', 0)
      FROM turn_deliveries WHERE thread_id = ?1 ORDER BY requested_at DESC, rowid DESC LIMIT 1";
    let last: Option<(String, bool)> = first(connection, last, [thread_id, session_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let Some((turn, true)) = last else {
        return Ok(None);
    };
    let theirs = "SELECT 1 FROM turn_delivery_inputs di JOIN user_inputs i ON i.id = di.user_input_id
      JOIN actors a ON a.id = i.author_actor_id AND a.kind = 'person' WHERE di.delivery_id = ?1 LIMIT 1";
    if !shows(connection, theirs, [&turn])? || asking(connection, thread_id)? {
        return Ok(None);
    }
    if let Some(until) = given_until(connection, thread_id, key)? {
        let later = "SELECT 1 FROM thread_items WHERE thread_id = ?1 AND created_at >= ?2 LIMIT 1";
        if !shows(connection, later, [thread_id, &until])? {
            return Ok(None);
        }
    }
    Ok(Some(project))
}

impl Runs {
    pub(super) async fn session_ended(&self, ended: &SessionEnd) -> Result<(), SessionError> {
        let (inner, thread_id) = (&self.0, &ended.thread_id);
        // Its writes still get a quick task's branch, whatever ended it.
        inner.changes.first_written(thread_id).await;
        if self.waits_outside(thread_id).await? {
            if ended.state != "completed" {
                return Ok(());
            }
            inner.release_external(thread_id, "lead_stopped").await?;
        }
        let Some(on) = self.on(thread_id).await? else {
            // Gone on its own in the middle of a turn after its plan, the lead is started again as a step's is, apart from what
            // else follows, as its start may take a while.
            if ended.state == "lost" {
                let (runs, ended) = (self.clone(), ended.clone());
                let again = async move {
                    if let Err(error) = runs.carries_on_lost(&ended).await {
                        tracing::warn!(%error, "Could not start a lost lead again");
                    }
                };
                drop((inner.background).fork("Runs.carryOnLost", &inner.scope, again));
            }
            return Ok(());
        };
        // Another agent took the thread over: the step carries on there, and the thread says the review didn't vanish.
        if ended.state == "superseded" {
            if on.step == StepKind::Review {
                let said = content! { Notice;
                    "source" => "runtime",
                    "severity" => "info",
                    "title" => "The review stopped: another agent took it over. It starts again there.",
                };
                let says = inner.write(move |writing| on.run.say(writing, &said));
                says.await?;
            }
            return Ok(());
        }
        if inner.sessions.on(thread_id).is_some() {
            return Ok(());
        }
        // It went while it asked the person something: their answer starts it again, so the question is the call.
        let thread = thread_id.clone();
        let asks = inner.read(move |connection| asking(connection, &thread));
        // A round that made nothing new ends with its lead (ADR-034).
        if asks.await? || self.quietly(&on, None).await? {
            return Ok(());
        }
        let key = format!("{}:{}:{}", on.run.id, on.step.as_str(), on.round);
        let (run, at, thread) = (on.run.clone(), key.clone(), thread_id.clone());
        let read = inner.read(move |connection| {
            Ok((
                last_agent(connection, &thread)?,
                soon_again(connection, &run, &at)?,
            ))
        });
        let (agent, soon) = read.await?;
        if ended.state == "lost" && !soon {
            return Box::pin(self.starts_again(&on, &key, agent)).await;
        }
        let asks = on.asks(agent.as_deref(), "session_ended", None);
        inner.stuck(&on.run, Some(&on.attempt.id), asks).await?;
        Ok(())
    }

    /// Starts a step again whose agent went on its own, as a restart carries one on: a lead's steps on the lead, its model and
    /// effort, told to carry on; a review's round again on its reviewer. Said in the task's thread keyed by the step; one that
    /// can't start needs the person.
    async fn starts_again(
        &self,
        on: &OnStep,
        key: &str,
        agent: Option<String>,
    ) -> Result<(), SessionError> {
        let inner = &self.0;
        let asked = on.asks(agent.as_deref(), "session_ended", None);
        let again = match (on.step, agent) {
            (StepKind::Implement | StepKind::Settle, _) => self.last_lead(&on.run).await?,
            (_, Some(agent_id)) => Planned {
                model: inner.model_on_step(&on.run, on.step, &agent_id).await?,
                agent_id,
                effort: None,
            },
            (_, None) => {
                inner.stuck(&on.run, Some(&on.attempt.id), asked).await?;
                return Ok(());
            }
        };
        let (run, said) = (on.run.clone(), started_again(key));
        let says = inner.write(move |writing| run.say(writing, &said));
        says.await?;
        let onto = Picked {
            agent_id: again.agent_id,
            ..Picked::default()
        };
        let payload = fields! { "threadId" => &on.run.thread, "startedAgain" => &on.attempt.id };
        let carrying = Carrying {
            model: Some(again.model),
            effort: Some(again.effort),
            ..Carrying::of(
                StepAnswer::Retry(onto),
                inner.sends_by(payload).await?,
                None,
            )
        };
        let carried = inner.carries_on(&on.run, Some(&on.attempt.id), &asked, carrying);
        let Err(error) = carried.await else {
            return Ok(());
        };
        if error.is_quit() {
            return Ok(());
        }
        let asks = (asked.with("why", "failed_to_start")).with("detail", inner.summarized(error));
        inner.stuck(&on.run, Some(&on.attempt.id), asks).await?;
        Ok(())
    }

    /// Who led a run's task last, and on what; else its plan's lead.
    async fn last_lead(&self, run: &Run) -> Result<Planned, ActError> {
        let thread = run.thread.clone();
        let last = self.0.read(move |connection| last_on(connection, &thread));
        if let Some(last) = last.await? {
            return Ok(last);
        }
        Ok(run.steps()?.implement.unwrap_or_else(|| Planned {
            agent_id: DEFAULT_LEAD.to_owned(),
            model: None,
            effort: None,
        }))
    }

    async fn carries_on_lost(&self, ended: &SessionEnd) -> Result<(), SessionError> {
        let inner = &self.0;
        let key = format!("lead:{}", ended.thread_id);
        let (lost, at) = (ended.clone(), key.clone());
        let project = inner.read(move |connection| {
            lost_in_turn(connection, (&lost.thread_id, &lost.session_id), &at)
        });
        let Some(project) = project.await? else {
            return Ok(());
        };
        if inner.sessions.on(&ended.thread_id).is_some() {
            return Ok(());
        }
        let at = At::of(&project, &ended.thread_id);
        let says =
            inner.write(move |writing| add_item(writing, &at, &started_again(&key)).map(drop));
        says.await?;
        inner.sessions.try_again(&ended.thread_id, false).await?;
        Ok(())
    }
}
