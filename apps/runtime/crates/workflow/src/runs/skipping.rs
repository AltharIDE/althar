//! A task's review skipped (`skipReview`, packages/runtime/src/workflow/runs/planChanges.ts): the one its run is to have, is on or
//! waits on the person for. Its run goes on without it, with what it found left open.

use althar_domain::{AggregateType, AttentionState, NodeAttemptState};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{Cause, Envelope, Fact, Writing, fields, set};
use althar_rt_place::policy::questions::touch_question;
use althar_rt_read::thread::ship::Route;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};

use super::Runs;
use super::record::Run;
use crate::changes::ship::skipping;
use crate::choices::review_after_merge;
use crate::failed::Failed;

/// A run's review under way, waiting for its place or on the person: its attempts, each with its node.
fn reviewing(connection: &Connection, run: &Run) -> Result<Vec<(String, String)>, ReadError> {
    let reviews = "SELECT a.id, a.node_id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      WHERE n.execution_id = ?1 AND n.node_key = 'review'
        AND a.state IN ('admitted', 'running', 'waiting_attention', 'held')";
    rows(connection, reviews, [&run.execution], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })
}

/// What one says it was skipped by.
struct Skipping<'a> {
    run: &'a Run,
    said: &'a Envelope,
}

impl Skipping<'_> {
    fn records(
        &self,
        writing: &Writing<'_>,
        (aggregate_type, aggregate_id, revision): (AggregateType, &str, i64),
        (kind, payload): (&'static str, Json),
    ) -> Result<(), ActError> {
        writing.record(&Fact {
            project_id: Some(&self.run.project),
            aggregate_type,
            aggregate_id,
            revision,
            kind,
            payload,
            actor_id: &self.said.actor_id,
            command_id: Some(&self.said.command_id),
        })?;
        Ok(())
    }

    /// Its reviews stop: gone on without, as when their call is abandoned.
    fn ends(&self, writing: &Writing<'_>, reviews: &[(String, String)]) -> Result<(), ActError> {
        let skipped = || fields! { "skipped" => true };
        for (id, node) in reviews {
            let ends = Move {
                to: NodeAttemptState::Cancelled,
                set: set!("node_attempts";
                    "hold_reason" => None::<String>,
                    "output" => skipped().text(),
                    "ended_at" => writing.timestamp()?,
                ),
                by: "runPlanChanges.skipReview",
            };
            let revision = move_attempt(writing, id, ends)?;
            writing.change(node, &set!("nodes"; "state" => "cancelled".to_owned()))?;
            let of = (AggregateType::NodeAttempt, id.as_str(), revision);
            self.records(writing, of, ("node_attempt.cancelled", skipped()))?;
        }
        Ok(())
    }

    /// What its reviewer asked the person is over: there is no review left to answer it for. Said as the agent going on without
    /// an answer, as the task does.
    fn withdraws(&self, writing: &Writing<'_>) -> Result<(), ActError> {
        let task = self.run.task.as_str();
        let asked: Vec<(String, String)> = writing.read(|connection| {
            let asked = "SELECT a.id, a.payload FROM attention_requests a JOIN threads t ON t.id = a.thread_id
              WHERE a.task_id = ?1 AND a.kind = 'question' AND a.state = 'open' AND t.kind = 'step' AND t.node_key = 'review'";
            let read = |row: &althar_record::rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
            rows(connection, asked, [task], read).map_err(ActError::from)
        })?;
        for (id, payload) in asked {
            let read = Json::parse(&payload);
            let mut payload =
                read.map_err(|error| ReadError::unreadable("a reviewer’s question", error))?;
            payload.set_before("withdrawn", "turn", &[]);
            let withdraw = Move {
                to: AttentionState::Withdrawn,
                set: set!("attention_requests"; "payload" => payload.text()),
                by: "runPlanChanges.skipReview",
            };
            let revision = move_attention(writing, &id, withdraw)?;
            let of = (AggregateType::AttentionRequest, id.as_str(), revision);
            self.records(writing, of, ("attention_request.withdrawn", fields! {}))?;
            touch_question(writing, &id)?;
        }
        Ok(())
    }

    /// Skips it: whether one was under way, or left a call for the person, and so stopped.
    fn skips(
        &self,
        writing: &Writing<'_>,
        system: &str,
        heads: Option<Json>,
    ) -> Result<bool, ActError> {
        let run = self.run;
        let plan = skipping::without_review(writing, &run.id, heads)?;
        let revision = writing.change(&run.id, &set!("runs"; "parameters" => plan.text()))?;
        let of = (AggregateType::Run, run.id.as_str(), revision);
        self.records(writing, of, ("run.review_skipped", fields! {}))?;
        let (reviews, called) = writing.read(|connection| {
            // A call that review's last round left for the person goes with it.
            let called = "SELECT 1 FROM attention_requests WHERE task_id = ?1 AND kind = 'stuck' AND state = 'open'
              AND json_extract(payload, '$.step') = 'review'";
            let called = first(connection, called, [&run.task], |_| Ok(()))?;
            Ok::<_, ActError>((reviewing(connection, run)?, called.is_some()))
        })?;
        self.ends(writing, &reviews)?;
        let stops = called || !reviews.is_empty();
        if stops {
            run.unstuck(writing, system)?;
        }
        self.withdraws(writing)?;
        Ok(stops)
    }
}

impl Runs {
    /// Has the task's Ship under way go as far as `route` from where it stands. Taken out of the route, its review stops behind
    /// the press, as `said`, as Skip review stops it, and the Ship goes on to its push.
    pub async fn route_ship(
        &self,
        cause: Cause,
        task_id: String,
        (route, said): (Route, Envelope),
    ) -> Result<(), Failed> {
        let inner = &self.0;
        let rerouted = (inner.changes).route_ship(cause.clone(), task_id.clone(), route);
        if rerouted.await? {
            let runs = self.clone();
            let skips = async move {
                if let Err(error) = Box::pin(runs.skip_review(&task_id, said)).await {
                    tracing::warn!(%error, "Could not stop the review of a Ship");
                }
            };
            drop((inner.background).fork("Runs.skipReview", &inner.scope, cause.over(skips)));
        }
        Ok(())
    }

    /// Skips the review a task's run is to have, or stops the one it is on, as `said`. Nothing where it has none.
    pub async fn skip_review(&self, task_id: &str, said: Envelope) -> Result<(), ActError> {
        let inner = &self.0;
        let Some(run) = inner.current(task_id).await? else {
            return Ok(());
        };
        if !skipping::reviews(&run.parameters)? {
            let of = run.clone();
            let under_way = inner.read(move |connection| reviewing(connection, &of));
            if under_way.await?.is_empty() {
                return Ok(());
            }
        }
        let heads = (inner.changes)
            .ships_now(task_id, &run.parameters)
            .await
            .map_err(Failed::into_act)?;
        let (of, system) = (run.clone(), inner.instance.system_id.clone());
        let skipped = inner.write(move |writing| {
            if !of.reads_going(writing)? {
                return Ok(None);
            }
            let skipping = Skipping {
                run: &of,
                said: &said,
            };
            skipping.skips(writing, &system, heads).map(Some)
        });
        let Some(stopped) = skipped.await? else {
            return Ok(());
        };
        if stopped {
            self.review_stopped(&run).await?;
        }
        let task = task_id.to_owned();
        (inner.write(move |writing| touch_card(writing, &task))).await
    }

    /// Whether a task is reviewed after it merges, whatever its project's rule, or as that says (`setReviewAfterMerge`): what
    /// holds for it now. Nothing waits on that review before the merge: one under way stops.
    pub async fn set_review_after_merge(
        &self,
        task_id: &str,
        review: Option<&str>,
        actor_id: &str,
    ) -> Result<String, ActError> {
        let inner = &self.0;
        let (task, by) = (task_id.to_owned(), actor_id.to_owned());
        let after = review.map(str::to_owned);
        let holds = inner
            .write(move |writing| review_after_merge(writing, &by, &task, after.as_deref()))
            .await?;
        if review == Some("review") {
            let said = Envelope {
                command_id: inner.ledger.making().id_as("cmd")?,
                command_type: "task.skip_review",
                actor_id: actor_id.to_owned(),
                on_behalf_of: None,
                device_id: inner.instance.device_id.clone(),
                aggregate_id: None,
                payload: fields! { "taskId" => task_id },
            };
            Box::pin(self.skip_review(task_id, said)).await?;
        }
        Ok(holds)
    }

    /// A review that stopped: its agent stops with it, and its run goes on to its ending.
    async fn review_stopped(&self, run: &Run) -> Result<(), ActError> {
        let inner = &self.0;
        let task = run.task.clone();
        let thread = inner.read(move |connection| {
            let thread =
                "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'step' AND node_key = 'review'";
            first(connection, thread, [&task], |row| row.get::<_, String>(0))
        });
        if let Some(thread) = thread.await? {
            inner.stops(&thread).await;
        }
        let of = run.clone();
        inner
            .write(move |writing| {
                let said = content!(Notice;
                    "source" => "runtime",
                    "severity" => "info",
                    "title" => "The review stopped: skipped, with what it found left open.",
                );
                of.say(writing, &said)
            })
            .await?;
        // As its plan is now.
        match inner.current(&run.task).await? {
            Some(now) if now.id == run.id => Box::pin(self.conclude(&now)).await,
            _ => Ok(()),
        }
    }
}
