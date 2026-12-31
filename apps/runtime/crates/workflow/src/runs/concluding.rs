//! How a run ends once its work is done (`conclude`, `finish`, `onBranch`, packages/runtime/src/workflow/runs/runs.ts): the
//! task's ending, if its plan has one, then the run is over and the task ready. Pushing and opening its pull request is
//! Althar's own step; if it can't, the person decides.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use althar_connectors::errors::Reason;
use althar_domain::{AggregateType, NodeAttemptState, RunState};
use althar_kit::errors::{ErrorCode, PushRefusal};
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::node_attempts::move_attempt;
use althar_record::{Writing, fields, set};
use althar_rt_place::worktrees::first_write::unbranched;
use althar_rt_store::cards::touch_card;
use althar_rt_store::plan_parameters::TaskEnd;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};
use futures_util::future::BoxFuture;

use super::admission::Attempt;
use super::record::{Run, Steps};
use super::service::{Inner, Runs};
use super::stuck_info::{On, StepKind, StuckInfo};
use crate::changes::{Ended, Ending};
use crate::failed::Failed;

/// How long a publish that may pass if tried again is left before it is.
const PUBLISH_AGAIN: Duration = Duration::from_secs(30);

/// How a task's work is published: none where nothing of it goes to a host.
fn end_of(end: &str) -> Option<TaskEnd> {
    match end {
        "draft" => Some(TaskEnd::Draft),
        "ready" => Some(TaskEnd::Ready),
        "none" => Some(TaskEnd::None),
        _ => None,
    }
}

/// Whether a publish's failure may pass if tried again (DEV-173): the code host failing or not answering, a push that couldn't
/// reach it, or git running past its time. Not one that won't: not connected, signed out, refused, or a request the host turned
/// down as it stands.
fn may_pass(failed: &Failed) -> bool {
    match failed {
        Failed::Host(failed) => matches!(failed.reason, Reason::Unreachable | Reason::RateLimited),
        Failed::Push(refused) => refused.why == PushRefusal::Unreachable,
        Failed::Git(failed) => failed.timed_out.is_some(),
        _ => false,
    }
}

/// Why a publish that didn't go needs the person: its host is to be connected, or refused the connection's sign-in for the
/// push, which is put right in Settings; or it failed, as its words say.
fn why_unpublished(failed: &Failed) -> &'static str {
    match failed {
        Failed::Act(ActError::Refused(code))
            if matches!(**code, ErrorCode::NotConnected { .. }) =>
        {
            "not_connected"
        }
        Failed::Push(refused)
            if refused.sign_in.is_some()
                && matches!(refused.why, PushRefusal::Forbidden | PushRefusal::Denied) =>
        {
            "push_refused"
        }
        _ => "failed_to_start",
    }
}

/// Whether a round's lead said it only answered the person: what it committed in passing waits for them (ADR-034).
fn only_answered(connection: &Connection, run: &Run) -> Result<bool, ReadError> {
    let answered: Option<Option<i64>> = first(
        connection,
        "SELECT json_extract(a.output, '$.answered') AS answered FROM node_attempts a JOIN nodes n ON n.id = a.node_id
            WHERE n.execution_id = ?1 AND n.node_key = 'implement' AND a.state = 'succeeded'
            ORDER BY a.ended_at DESC, a.rowid DESC LIMIT 1",
        [&run.execution],
        |row| row.get(0),
    )?;
    Ok(answered.flatten() == Some(1))
}

/// A run's attempt to publish still under way.
fn publishing(connection: &Connection, run: &Run) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
            WHERE n.execution_id = ?1 AND n.node_key = 'publish' AND a.state IN ('admitted', 'running')
            ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1",
        [&run.execution],
        |row| row.get(0),
    )
}

fn unsaid(writing: &Writing<'_>, run: &Run) -> Result<(), ActError> {
    let said = content!(Notice;
        "source" => "runtime",
        "severity" => "info",
        "title" => "What the follow-up committed isn't in a pull request yet.",
    );
    run.say(writing, &said)
}

impl Runs {
    /// A run whose work is done goes to its ending, and is over. What its step made is in the record by then: failed before its
    /// publishing could ask, or as it was kept, its run would read as going on with nothing under way. The person is asked, as
    /// of a publishing that failed.
    pub(super) fn conclude<'a>(&'a self, run: &'a Run) -> BoxFuture<'a, Result<(), ActError>> {
        Box::pin(self.ends_or_asks(run))
    }

    async fn ends_or_asks(&self, run: &Run) -> Result<(), ActError> {
        let Err(error) = self.concludes(run).await else {
            return Ok(());
        };
        let inner = &self.0;
        if inner.scope.is_closed() {
            return Ok(());
        }
        tracing::warn!(%error, "Could not end a run whose work is done");
        let its = run.clone();
        let left = inner.read(move |connection| publishing(connection, &its));
        let left = left.await?;
        inner.unpublished(run, left.as_deref(), error.into()).await
    }

    async fn concludes(&self, run: &Run) -> Result<(), ActError> {
        let (inner, steps) = (&self.0, run.steps()?);
        let (task, device) = (run.task.clone(), inner.instance.device_id.clone());
        // A quick task whose lead changed nothing in the repository has no branch, and nothing to send anywhere: it is done.
        let plain = inner.read(move |connection| unbranched(connection, &device, &task));
        if plain.await? {
            inner.finish(run).await?;
            return Ok(());
        }
        if steps.ships {
            inner.changes.carry_ship_on(run).await;
            return Ok(());
        }
        // But for the round a quick task was made a change in, which ends as the person asked.
        if run.plan.is_none() && !steps.publishes {
            return self.round_over(run, &steps).await;
        }
        // The plan's ending, else the project's, as when a plan is made: one made while the host wasn't connected opens its pull
        // request if it is by now. A quick task's stays on this computer, and says nothing of a host.
        let of = (run.project.as_str(), run.task.as_str());
        let ruled = match &steps.end {
            Some(end) => Some(end.clone()),
            None if steps.here => None,
            None => inner.changes.end_for(of, true).await?,
        };
        // The project keeps its tasks' work on this computer: nothing goes up, as for a plan that says so itself.
        let kept = steps.here || ruled.as_deref() == Some("here");
        let Some(end) = ruled.filter(|end| end != "here") else {
            if !kept {
                inner.on_branch(run).await?;
            }
            inner.finish(run).await?;
            return Ok(());
        };
        inner.publishes(run, end).await
    }

    /// A round of work's commits go to the task's open pull request as its lead's turn ends (ADR-072); after its last merged or
    /// closed, they open the next by themselves, a draft, as a plan's ending opens the first, where the project's rules would
    /// have (ADR-034).
    async fn round_over(&self, run: &Run, steps: &Steps) -> Result<(), ActError> {
        let inner = &self.0;
        // A quick task's work isn't for a pull request, unless the person has it made a change: nothing to open.
        let after = match steps.here {
            true => Vec::new(),
            false => inner.changes.unshipped(&run.task).await.unwrap_or_default(),
        };
        if after.is_empty() {
            inner.finish(run).await?;
            inner.changes.settles_if_merged(&run.task).await;
            return Ok(());
        }
        // Only a task that had a pull request, in any of its repositories: one whose project leaves its work on its branch, or on
        // no host, stays so, and so does one whose plan ends with its branch now (it dropped its pull request).
        let had = inner.changes.has_any(&run.task).await.unwrap_or(false);
        let end = match had && steps.end.as_deref() != Some("none") {
            false => None,
            true => {
                let of = (run.project.as_str(), run.task.as_str());
                inner.changes.end_for(of, true).await.unwrap_or(None)
            }
        };
        let its = run.clone();
        let answered = inner.read(move |connection| only_answered(connection, &its));
        // Said before the round ends, so whatever reads it ended finds it said.
        if !matches!(end.as_deref(), Some("draft" | "ready")) || answered.await? {
            let its = run.clone();
            inner.write(move |writing| unsaid(writing, &its)).await?;
            inner.finish(run).await?;
            inner.changes.settles_if_merged(&run.task).await;
            return Ok(());
        }
        // Under way from before the round ends until it opens or can't, so its card never reads Ready in between (DEV-173).
        let opening = inner.changes.opening_next(&run.task);
        if !inner.finish(run).await? {
            // Stopped as it ended, nothing goes up: resumed, it ends again, and opens it then.
            drop(opening);
            inner.touch(&run.task).await;
            return Ok(());
        }
        inner.changes.settles_if_merged(&run.task).await;
        // Apart: publishing takes the task's lock, which what ends the round may hold. Where it can't, the card offers it.
        let (runs, its) = (self.clone(), run.clone());
        let next = async move {
            let inner = &runs.0;
            let opened = Box::pin(inner.changes.open_next(its.task.clone()));
            if let Err(error) = opened.await
                && !inner.scope.is_closed()
            {
                tracing::warn!(%error, "Could not open the next pull request");
                let of = its.clone();
                let saying = inner.write(move |writing| unsaid(writing, &of));
                if let Err(error) = saying.await {
                    tracing::warn!(%error, "Could not say what is in no pull request yet");
                }
            }
            drop(opening);
            inner.touch(&its.task).await;
        };
        (inner.background).fork("Runs.openNext", &inner.scope, next);
        Ok(())
    }
}

impl Inner {
    /// What was committed since the run's publishing stopped waits for Ship, as the run ends without it.
    pub(super) async fn holds_past_step(&self, run: &Run) -> Result<(), ActError> {
        let holding = self.changes.hold_past_step(&run.task, run.id.clone());
        Box::pin(holding).await.map_err(|failed| match failed {
            Failed::Act(error) => error,
            Failed::Git(error) => ActError::Read(ReadError::Git(error)),
            other => ActError::Read(ReadError::Refused {
                by: "ToolRefused",
                words: other.says(),
            }),
        })
    }

    /// A run is over, its work done: unless its task's stop suspended it meanwhile. Whether it is.
    pub(super) async fn finish(&self, run: &Run) -> Result<bool, ActError> {
        self.holds_past_step(run).await?;
        let (its, system) = (run.clone(), self.instance.system_id.clone());
        let ending = move |writing: &Writing<'_>| its.ends(writing, &system, RunState::Succeeded);
        let over = self.write(ending).await?;
        self.changes.rests(&run.task).await;
        self.touched(run).await?;
        Ok(over)
    }

    /// A task that ends on its branch says why, and how its pull request can still open.
    async fn on_branch(&self, run: &Run) -> Result<(), ActError> {
        let host = self.changes.host_for(&run.project).await.unwrap_or(None);
        // The window says it in its language, by its `copy`; the title is the English an older window still shows.
        let said = match host {
            None => content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => "The task ends on its branch.",
                "copy" => fields! { "key" => "endsOnBranch" },
            ),
            Some(host) => content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("The task ends on its branch: {host} isn't connected."),
                "description" => format!("Connect {host} from the project, then open the pull request."),
                "copy" => fields! {
                    "key" => "endsOnBranchHost",
                    "with" => fields! { "host" => host.as_str() },
                },
            ),
        };
        let its = run.clone();
        self.write(move |writing| its.say(writing, &said)).await
    }

    /// The run's `publish` step: what it committed goes to its host as it ends, and the run is over once it has; what keeps it
    /// from going is the person's.
    async fn publishes(&self, run: &Run, end: String) -> Result<(), ActError> {
        let Some(attempt) = self.publish_begins(run, end.clone()).await? else {
            return Ok(());
        };
        let opened = Arc::new(AtomicBool::new(false));
        let first = self.published(run, &attempt, (&end, &opened)).await;
        // A failure that may pass is tried again once by itself, after a pause, unless it was stopped meanwhile: only a second
        // asks the person (DEV-173). Publishing again adopts what the first did on the host.
        let published = match first {
            Err(failed) if may_pass(&failed) => {
                self.background.clock().sleep(PUBLISH_AGAIN).await;
                let (its, id) = (run.clone(), attempt.id.clone());
                match self
                    .write(move |writing| still_publishes(writing, &its, &id))
                    .await?
                {
                    true => self.published(run, &attempt, (&end, &opened)).await,
                    false => Err(failed),
                }
            }
            first => first,
        };
        match published {
            Ok(ended) => self.publish_over(run, &attempt, ended).await,
            // Cut short as Althar stops: the next launch carries on from what went.
            Err(_) if self.scope.is_closed() => Ok(()),
            Err(failed) => {
                tracing::warn!(error = %failed, "What a run committed didn’t go up");
                self.unpublished(run, Some(&attempt.id), failed).await?;
                // One of several that opened before the rest failed is asked about at once, but after its run says they did.
                if opened.load(Ordering::Relaxed) {
                    self.changes.refresh(&run.task);
                }
                Ok(())
            }
        }
    }

    /// Asks the person about what a run committed that didn't go up, or its end that couldn't be kept.
    async fn unpublished(
        &self,
        run: &Run,
        attempt: Option<&str>,
        failed: Failed,
    ) -> Result<(), ActError> {
        // Kept before the person is asked, where its publishing stopped before it could: they are asked all the same.
        if let Err(error) = Box::pin(self.changes.keep_sends(&run.task, &run.id)).await {
            tracing::warn!(%error, "Could not keep what a run was to send");
        }
        let why = why_unpublished(&failed);
        let detail = self.in_a_line(failed);
        let on = On {
            step: StepKind::Publish,
            round: 0,
            agent_id: None,
        };
        let told = StuckInfo::new(on, why, Some(&detail));
        self.stuck(run, attempt, told).await.map(drop)
    }

    /// Admitted and under way in one transaction, which a stop can't come between: once it is running, publishing has begun.
    async fn publish_begins(&self, run: &Run, end: String) -> Result<Option<Attempt>, ActError> {
        let (its, own) = (run.clone(), self.own());
        let system = self.instance.system_id.clone();
        let beginning = move |writing: &Writing<'_>| {
            let config = fields! { "end" => end };
            let step = ("publish", 0);
            let admitted = (own.admitting()).admit(writing, &its, step, &config, &fields! {})?;
            let Some(attempt) = admitted else {
                return Ok(None);
            };
            let runs = Move {
                to: NodeAttemptState::Running,
                set: set!("node_attempts"; "started_at" => writing.timestamp()?),
                by: "Runs.conclude",
            };
            let revision = move_attempt(writing, &attempt.id, runs)?;
            let of = (AggregateType::NodeAttempt, attempt.id.as_str(), revision);
            its.record(writing, &system, of, ("node_attempt.running", fields! {}))?;
            touch_card(writing, &its.task)?;
            Ok(Some(attempt))
        };
        self.write(beginning).await
    }

    async fn published(
        &self,
        run: &Run,
        attempt: &Attempt,
        (end, opened): (&str, &Arc<AtomicBool>),
    ) -> Result<Ended, Failed> {
        let ending = Ending {
            run_id: run.id.clone(),
            attempt_id: attempt.id.clone(),
            end: end_of(end).unwrap_or(TaskEnd::None),
            opened: opened.clone(),
        };
        Box::pin(self.changes.publish_ending(run.task.clone(), ending)).await
    }

    /// Stopped or abandoned while it published, what it did on the host is said, and the run waits: publishing again, as
    /// resuming does, adopts what is there.
    async fn publish_over(
        &self,
        run: &Run,
        attempt: &Attempt,
        ended: Ended,
    ) -> Result<(), ActError> {
        let (its, attempt) = (run.clone(), attempt.clone());
        let (system, opened) = (self.instance.system_id.clone(), ended.change.is_some());
        let over = move |writing: &Writing<'_>| {
            let said = content!(StepResult;
                "step" => "publish",
                "round" => 0,
                "summary" => ended.summary,
                "change" if ended.change,
            );
            if !still_publishes(writing, &its, &attempt.id)? {
                return its.say(writing, &said);
            }
            let done = (NodeAttemptState::Succeeded, ended.published);
            its.ended(writing, &system, &attempt, done)?;
            its.unstuck(writing, &system)?;
            its.say(writing, &said)?;
            its.ends(writing, &system, RunState::Succeeded)?;
            Ok(())
        };
        self.write(over).await?;
        self.changes.rests(&run.task).await;
        self.touched(run).await?;
        // What it opened is asked about at once, but after the run says it did.
        if opened {
            self.changes.refresh(&run.task);
        }
        Ok(())
    }
}

/// Whether a run's publish is still under way: neither it nor its run was stopped.
fn still_publishes(writing: &Writing<'_>, run: &Run, attempt_id: &str) -> Result<bool, ActError> {
    let state = run.state_of(writing, attempt_id)?;
    Ok(state.as_deref() == Some("running") && run.reads_going(writing)?)
}
