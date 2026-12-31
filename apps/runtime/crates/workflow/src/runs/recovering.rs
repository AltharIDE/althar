//! A step at work when Althar stopped, carried on by itself as Althar starts again (`interrupted` and `carryOnAfterRestart`,
//! packages/runtime/src/workflow/runs/recovery.ts), as the person's resume would carry it on, and the thread says so in a line.
//! A lead that asked the person a question still waits on them. A step Althar crashed on twice, the second time before its
//! agent had been at it for a while, needs the person instead, so it doesn't start over forever; quitting or restarting Althar
//! never counts. A step on an agent takes a place among those at work on this computer like any other, in the order they were
//! first admitted, so those that were working go before what waited behind them; publishing, which is Althar's own, takes none.
//! A Ship's publishing is carried on by itself (`changes/ship/recovery.rs`).

use std::sync::Arc;

use althar_domain::{AggregateType, NodeAttemptState};
use althar_record::fields;
use althar_record::rusqlite::Connection;
use althar_record::set;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_store::items::Content;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};
use futures_util::StreamExt;

use super::admission::Attempt;
use super::capacity::OnStep;
use super::ends::reads::asking;
use super::kept_answers::kept_in;
use super::record::{Planned, Run, current_run};
use super::service::{Inner, Runs};
use super::stuck_info::{On, StepKind, StuckInfo};
use crate::changes::ship::recovery::{crashed_again, last_carried};

/// How many steps that take no place are carried on at once.
const AT_ONCE: usize = 3;

/// A step a stop cut short.
struct Left {
    run: Run,
    step: StepKind,
    attempt: Attempt,
    round: i64,
    /// The agent it ran on, on its model; for one not started yet, the plan's for the step. None for Althar's own.
    ran_on: Option<Planned>,
    admitted_at: String,
    input: String,
    /// The answer it was let into its place with, before its agent had started.
    output: Option<String>,
    /// It needed the person after restarts, by a version that couldn't tell them from crashes.
    paused: bool,
}

/// What its thread says of a step as Althar starts.
struct Stands {
    /// Paused for a crash, not for a restart an earlier version counted.
    crashed: bool,
    crashed_again: bool,
    /// Its lead asked the person something.
    asks: bool,
    /// Its lead's last turn was over.
    rested: bool,
}

/// What Althar's threads say of a step it carries on: kept first, so a crash while it starts counts as one soon after.
fn restarted_words(node: &str, after_crash: bool) -> Content {
    content! { Notice;
        "source" => "runtime",
        "severity" => "info",
        "title" => "Carried on after Althar restarted.",
        "restarted" => node,
        "crashed" if after_crash.then_some(true),
    }
}

/// The steps the last stop cut short, but for the publishing of a Ship, and, after a quit, those an earlier version paused for
/// restarts.
fn left_of(connection: &Connection, after_crash: bool) -> Result<Vec<Left>, ReadError> {
    struct Row {
        task: String,
        key: String,
        attempt: Attempt,
        round: i64,
        ran_on: Option<Planned>,
        admitted_at: String,
        input: String,
        state: String,
        output: Option<String>,
    }
    let steps: Vec<Row> = rows(
        connection,
        "SELECT r.task_id, n.node_key, n.id AS node_id, a.id AS attempt_id, n.iteration, a.admitted_at, a.input, a.state, a.output,
              coalesce(s.agent_id, json_extract(n.config, '$.agentId')) AS ran_on,
              CASE WHEN s.id IS NULL THEN json_extract(n.config, '$.model') ELSE s.model END AS ran_model
            FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
            JOIN node_attempts a ON a.node_id = n.id LEFT JOIN provider_sessions s ON s.id = a.provider_session_id
            WHERE r.state = 'running' AND NOT (n.node_key = 'publish' AND json_type(r.parameters, '$.ships') IS NOT NULL)
              AND (a.state IN ('admitted', 'running') OR (?1 = 1
              AND a.state = 'waiting_attention' AND EXISTS (SELECT 1 FROM attention_requests q WHERE q.node_attempt_id = a.id
                AND q.kind = 'stuck' AND q.state = 'open' AND json_extract(q.payload, '$.why') = 'restarted')))",
        [i64::from(!after_crash)],
        |row| {
            let model = row.get(10)?;
            let ran_on = row.get::<_, Option<String>>(9)?.map(|agent_id| Planned {
                agent_id,
                model,
                effort: None,
            });
            Ok(Row {
                task: row.get(0)?,
                key: row.get(1)?,
                attempt: Attempt {
                    node: row.get(2)?,
                    id: row.get(3)?,
                },
                round: row.get(4)?,
                admitted_at: row.get(5)?,
                input: row.get(6)?,
                state: row.get(7)?,
                output: row.get(8)?,
                ran_on,
            })
        },
    )?;
    let mut left = Vec::new();
    for step in steps {
        let Some((run, kind)) = current_run(connection, &step.task)?.zip(StepKind::of(&step.key))
        else {
            continue;
        };
        let admitted = step.state == NodeAttemptState::Admitted.as_str();
        left.push(Left {
            run,
            step: kind,
            attempt: step.attempt,
            round: step.round,
            ran_on: step.ran_on,
            admitted_at: step.admitted_at,
            input: step.input,
            output: step.output.filter(|_| admitted),
            paused: step.state == NodeAttemptState::WaitingAttention.as_str(),
        });
    }
    Ok(left)
}

impl Stands {
    fn read(
        connection: &Connection,
        (run, node): (&Run, &str),
        after_crash: bool,
    ) -> Result<Self, ReadError> {
        let last = "SELECT state FROM turn_deliveries WHERE thread_id = ?1 ORDER BY requested_at DESC, rowid DESC LIMIT 1";
        let last: Option<String> = first(connection, last, [&run.thread], |row| row.get(0))?;
        Ok(Self {
            crashed: last_carried(connection, run, node)?.is_some_and(|(_, crashed)| crashed),
            crashed_again: after_crash && crashed_again(connection, run, node)?,
            asks: asking(connection, &run.thread)?,
            rested: last.as_deref() == Some("completed"),
        })
    }
}

impl Runs {
    /// Marks the steps the last stop cut short, before anything is given a place: each waits for its own again, or on the
    /// person, or is over; what is Althar's own to publish carries on once the first screen is there. One that can't be marked
    /// is left as it stands, the others marked all the same.
    pub async fn carries_on_left(&self) {
        let inner = &self.0;
        let after_crash = inner.after_crash;
        let left = match inner
            .read(move |connection| left_of(connection, after_crash))
            .await
        {
            Ok(left) => left,
            Err(error) => {
                tracing::warn!(%error, "Could not read the steps a restart stopped");
                return;
            }
        };
        let mut publishing = Vec::new();
        for step in left {
            match self.marks(&step).await {
                Ok(true) => publishing.push(step),
                Ok(false) => {}
                Err(error) => tracing::warn!(%error, "Could not mark a step a restart stopped"),
            }
        }
        if publishing.is_empty() {
            return;
        }
        let runs = self.clone();
        let carrying = async move {
            let each = futures_util::stream::iter(publishing);
            let publishes = |step: Left| {
                let runs = runs.clone();
                async move {
                    if let Err(error) = runs.publishes_left(&step).await {
                        tracing::warn!(%error, "Could not carry on a step a restart stopped");
                    }
                }
            };
            each.for_each_concurrent(AT_ONCE, publishes).await;
        };
        let gate = inner.agents.base.after_open.clone();
        drop((inner.background).after_open("Runs.carryOn", &inner.scope, gate, carrying));
    }

    /// Marks one: whether it is Althar's own publishing, to carry on.
    async fn marks(&self, left: &Left) -> Result<bool, ActError> {
        let inner = &self.0;
        let (run, attempt, after_crash) = (&left.run, &left.attempt, inner.after_crash);
        let (of, node) = (run.clone(), attempt.node.clone());
        let stands =
            inner.read(move |connection| Stands::read(connection, (&of, &node), after_crash));
        let stands = stands.await?;
        let system = inner.instance.system_id.clone();
        if left.paused {
            // By crashes, it still waits on the person; by restarts an earlier version counted, it carries on.
            if stands.crashed {
                return Ok(false);
            }
            let (of, system) = (run.clone(), system.clone());
            inner
                .write(move |writing| of.unstuck(writing, &system))
                .await?;
        }
        // Let into its place as the person had answered, but stopped before its agent had started: it goes on with that answer.
        if let Some((place, since)) = kept_in(left.output.as_deref()) {
            if stands.crashed_again {
                inner
                    .asks_what_was_answered(run, &attempt.id, left.output.as_deref())
                    .await?;
            } else {
                let mut place = place;
                place.set_before("restarted", true, &[]);
                inner.waits_again(run, &attempt.id, (place, since)).await?;
            }
            return Ok(false);
        }
        // Their answer carries the step on.
        if left.step != StepKind::Review && stands.asks {
            let (of, attempt) = (run.clone(), attempt.id.clone());
            let waits = inner.write(move |writing| {
                let waits = Move {
                    to: NodeAttemptState::WaitingAttention,
                    set: set!("node_attempts";),
                    by: "runRecovery.interrupted",
                };
                let revision = move_attempt(writing, &attempt, waits)?;
                let of_it = (AggregateType::NodeAttempt, attempt.as_str(), revision);
                let asks = fields! { "question" => true };
                of.record(
                    writing,
                    &system,
                    of_it,
                    ("node_attempt.waiting_attention", asks),
                )
            });
            waits.await?;
            return Ok(false);
        }
        // A round of work whose lead's last turn was over waited on the person: as that turn's end would have, it ends where it
        // made nothing new (ADR-034). One cut short by the stop is carried on, as any step.
        let round = run.plan.is_none() && left.step == StepKind::Implement;
        if round && stands.rested {
            let on = left.on_step(left.input.clone());
            if Box::pin(self.quietly(&on, None)).await? {
                return Ok(false);
            }
        }
        if stands.crashed_again {
            let on = On {
                step: left.step,
                round: left.round,
                agent_id: left.ran_on.as_ref().map(|ran| ran.agent_id.as_str()),
            };
            let asks = StuckInfo::new(on, "restarted", None);
            inner.stuck(run, Some(&attempt.id), asks).await?;
            return Ok(false);
        }
        if left.step == StepKind::Publish {
            return Ok(true);
        }
        let place = fields! { "how" => "restart" };
        inner
            .waits_again(run, &attempt.id, (place, left.admitted_at.clone()))
            .await?;
        Ok(false)
    }

    /// Tries a run's own publishing again: one that can't needs the person.
    async fn publishes_left(&self, left: &Left) -> Result<(), ActError> {
        let (inner, run) = (&self.0, &left.run);
        inner.says_restarted(run, &left.attempt.node).await?;
        let published = Box::pin(self.publishes_again(run, Some(&left.attempt.id))).await;
        let Err(error) = published else {
            return Ok(());
        };
        let on = left.on_step("{}".to_owned());
        let asks = on.asks(None, "restarted", None);
        inner
            .not_carried_on(&on, asks, SessionError::from(error))
            .await
    }
}

impl Left {
    fn on_step(&self, input: String) -> OnStep {
        OnStep {
            run: self.run.clone(),
            step: self.step,
            attempt: self.attempt.clone(),
            output: None,
            input,
            round: self.round,
        }
    }
}

impl Inner {
    /// Has a step wait for a place as `place` says, since when it was first let in.
    async fn waits_again(
        &self,
        run: &Run,
        attempt_id: &str,
        (place, since): (althar_record::json::Json, String),
    ) -> Result<(), ActError> {
        let (of, attempt, own) = (run.clone(), attempt_id.to_owned(), self.own());
        let waits = move |writing: &althar_record::Writing<'_>| {
            (own.admitting()).wait_for_place(writing, &of, &attempt, place, Some(&since))
        };
        self.write(waits).await
    }

    /// Says in its task's thread that Althar carries a step on.
    pub(super) async fn says_restarted(&self, run: &Run, node: &str) -> Result<(), ActError> {
        self.say(run, restarted_words(node, self.after_crash)).await
    }

    /// Carries on a step a restart stopped, now it has a place: a lead's on the lead as it last was, told to carry on, and a
    /// review's round again on the reviewer it `ran_on`. One out of usage goes the way a limit takes it, held or handed on; one
    /// that can't start needs the person.
    pub(super) async fn carries_on_restarted(
        self: &Arc<Self>,
        on: &OnStep,
        ran_on: Option<Planned>,
    ) -> Result<(), ActError> {
        let its = match on.step {
            StepKind::Review => ran_on,
            _ => None,
        };
        let on_it = match its {
            Some(reviewer) => reviewer,
            None => self.last_lead(&on.run).await?,
        };
        let asked = on.asks(Some(&on_it.agent_id), "restarted", None);
        let out = (self.limits().out(&on_it.agent_id, Some(&on.run.project))).await?;
        let carried = match out {
            Some(out) => {
                let account = (out.agent_id.as_str(), Some(out.account_id.as_str()));
                Box::pin(self.out_of_usage(on, account)).await
            }
            None => {
                self.says_restarted(&on.run, &on.attempt.node).await?;
                let payload =
                    fields! { "threadId" => &on.run.thread, "restarted" => &on.attempt.id };
                self.tried_again(on, &asked, (on_it, payload)).await
            }
        };
        match carried {
            Ok(()) => Ok(()),
            Err(error) => self.not_carried_on(on, asked, error).await,
        }
    }

    /// A step Althar carried on by itself that couldn't be needs the person, as when a plan starts; not one only Althar closing
    /// called off, which the next launch carries on.
    pub(super) async fn not_carried_on(
        &self,
        on: &OnStep,
        asked: StuckInfo,
        error: SessionError,
    ) -> Result<(), ActError> {
        if error.is_quit() {
            return Ok(());
        }
        let asks = (asked.with("why", "failed_to_start")).with("detail", self.summarized(error));
        self.stuck(&on.run, Some(&on.attempt.id), asks)
            .await
            .map(drop)
    }
}
