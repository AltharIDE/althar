//! What the person should know of how a turn ended, said in its thread, on its task's card, and of its account.

use std::sync::Arc;

use althar_agents::connection::CompactionStatus;
use althar_agents::failures::{AgentError, Failure};
use althar_domain::{AggregateType, kinds};
use althar_record::json::Json;
use althar_record::{Fact, fields, set};
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::add_item;
use althar_rt_store::items::recorder::compacted_span;
use althar_rt_store::live::TurnStopper;
use althar_rt_store::reads::first;
use althar_rt_store::reserve::full_words;
use althar_rt_store::{ActError, Lane, ReadError, content};

use super::super::Core;
use super::super::running::{Held, Running};
use super::giving::Turning;
use super::outcome::{DISK_FULL, Outcome};
use crate::state::words::{INTERRUPTED, compacted_words};

impl Core {
    /// What the turn did to its agent's context is in its thread before the turn reads as over, so one that reads the thread
    /// once it is over reads that too.
    pub(super) async fn say_compaction(
        &self,
        running: &Running,
        turning: &Turning,
        outcome: &Outcome,
    ) {
        let (items, name) = (&turning.items, running.agent.name.as_str());
        let completed = outcome.state == "completed";
        // One the agent left under way ends with its turn: done where the turn was, stopped otherwise.
        if items.compaction() == Some(CompactionStatus::InProgress) {
            let status = {
                let mut now = running.now();
                now.context.native_compacting = false;
                if completed {
                    now.context.mark_compacted(&running.thread);
                    CompactionStatus::Completed
                } else {
                    CompactionStatus::Cancelled
                }
            };
            if let Err(error) = items.settle_compaction(status).await {
                tracing::debug!(%error, "Could not settle a compaction");
            }
        }
        if !outcome.compacting {
            return;
        }
        // One the agent reported has its own line already: how far it took the context goes under it.
        let reported = items.compaction();
        let before = turning.context;
        let after = running.now().context.used.map(|context| context.used);
        let failed = outcome.went.compact_failed;
        // Some adapters finish the command without a lifecycle update. Others may leave one in progress as the turn ends.
        let done = reported.is_none() || reported == Some(CompactionStatus::Completed);
        if completed && !failed && done {
            running.now().context.mark_compacted(&running.thread);
        }
        if reported == Some(CompactionStatus::Completed)
            && let Some(span) = compacted_span(before, after)
            && let Err(error) = items.describe_compaction(&span).await
        {
            tracing::debug!(%error, "Could not say how far a compaction took a context");
        }
        // Otherwise it says how far it took the context, as the agent says it; or that it didn't.
        if !(completed && reported.is_none()) {
            return;
        }
        let said = match failed {
            true => content! { Notice;
                "source" => "runtime", "severity" => "warning",
                "title" => format!("{name} couldn't compact its context."),
            },
            false => content! { Notice;
                "source" => "runtime", "severity" => "info",
                "title" => compacted_words(name, before, after),
            },
        };
        let at = running.at(Some(turning.id()));
        let kept = self
            .ledger
            .write(None, move |writing| add_item(writing, &at, &said).map(drop));
        let kept: Result<(), ActError> = kept.await;
        if let Err(error) = kept {
            tracing::warn!(%error, "Could not say how a compaction went");
        }
    }

    /// Only what is left aside waits: nothing more goes until the person's own word.
    async fn hold_what_is_aside(&self, running: &Running) -> Result<(), ReadError> {
        {
            let now = running.now();
            if now.held.is_some() || now.blocked.is_none() {
                return Ok(());
            }
        }
        let waiting = self.queued_on(running.thread_id()).await?;
        let mut now = running.now();
        if !waiting.is_empty() && waiting.iter().all(|id| now.is_blocked(id)) {
            now.held = Some(Held::Recovery);
        }
        Ok(())
    }

    /// Says in the thread what the person should know of how it ended, and reads its task's card again.
    pub(super) async fn say_ended(
        self: &Arc<Self>,
        running: &Arc<Running>,
        turning: &Turning,
        outcome: &Outcome,
    ) -> Result<(), ActError> {
        self.hold_what_is_aside(running).await?;
        let name = running.agent.name.as_str();
        let turn_id = turning.id();
        let class = outcome.error_class;
        if class == Some(DISK_FULL) {
            let said = content! { Notice;
                "source" => "runtime",
                "severity" => "error",
                "title" => full_words::TITLE,
                "description" => full_words::TURN,
                "failure" => DISK_FULL,
            };
            self.say_in_turn(running, turn_id, said).await?;
        } else if self.says_failure(running, outcome).await? {
            // A prompt the agent failed ends its turn with the agent's error, or the person waits on an answer that isn't
            // coming. Signed out, the agent's own words stay as its detail, under a headline that says it plainly.
            let title = match class {
                Some("auth_required") => format!("{name} is signed out."),
                _ => format!("{name} couldn't answer."),
            };
            let said = content! { Notice;
                "source" => "agent",
                "severity" => "error",
                "title" => title,
                "description" if outcome.said.clone(),
                "failure" => class,
            };
            self.say_in_turn(running, turn_id, said).await?;
        }
        // A step can report mid-turn, so its task is ready only once the turn is over: its card is read again. Its commits go
        // up a moment after, under way meanwhile: once that moment is over, it is read again.
        if let Some(task) = running.thread.task_id() {
            let task_id = task.to_owned();
            let touched = self.reserve.kept(|| {
                let task = task_id.clone();
                self.ledger
                    .write(None, move |writing| touch_card(writing, &task))
            });
            let touched: Result<(), ActError> = touched.await;
            touched?;
            self.touch_after(task_id);
        }
        if outcome.held == Some(Held::UsageLimit) || class == Some(Failure::UsageLimit.as_str()) {
            self.account_limited(running, outcome.went.resets_at())
                .await?;
        }
        // The person stopped it: the thread says so where it stopped.
        if outcome.state == "interrupted" && outcome.stopped_by == Some(TurnStopper::Person) {
            let said = content! { Notice;
                "source" => "runtime",
                "severity" => "info",
                "role" => "interrupted",
                "title" => INTERRUPTED,
            };
            self.say_in_turn(running, turn_id, said).await?;
        }
        Ok(())
    }

    /// Whether the thread says a turn's failure: not one said elsewhere. A usage limit is said by what carries the work on, as
    /// a step's lost connection is; a refused prompt is tried again; a lost session is said where it is started afresh, or
    /// where it can't be.
    async fn says_failure(&self, running: &Running, outcome: &Outcome) -> Result<bool, ReadError> {
        let failed = matches!(outcome.went.failed, Some(AgentError::RequestFailed(_)))
            || (outcome.went.ended.as_ref()).is_some_and(|ended| ended.failure.is_some());
        let elsewhere = outcome.held == Some(Held::UsageLimit) || outcome.is_lost();
        if !failed || elsewhere || outcome.is_refused() {
            return Ok(false);
        }
        if outcome.held != Some(Held::Transient) {
            return Ok(true);
        }
        let session = running.session_id.clone();
        let owned = self.reads.run(Lane::Interactive, move |connection| {
            first(
                connection,
                "SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
                WHERE a.provider_session_id = ?1 AND r.state = 'running'
                  AND (a.state IN ('admitted', 'running') OR (a.state = 'held' AND a.hold_reason = 'agent_unavailable')) LIMIT 1",
                [session],
                |row| row.get::<_, i64>(0),
            )
        });
        Ok(owned.await?.is_none())
    }

    /// Adds a line of a turn's to its thread, as soon as there is room for it.
    async fn say_in_turn(
        &self,
        running: &Running,
        turn_id: &str,
        said: althar_rt_store::items::Content,
    ) -> Result<(), ActError> {
        let at = running.at(Some(turn_id));
        let kept = self.reserve.kept(|| {
            let (at, said) = (at.clone(), said.clone());
            self.ledger
                .write(None, move |writing| add_item(writing, &at, &said).map(drop))
        });
        kept.await
    }

    /// A usage limit belongs to the account the session runs on, not the agent. A cached reading may still say 98% when the
    /// turn runs out: it is read again before its limit is said, so what steers around it can wait for the real reset.
    async fn account_limited(
        &self,
        running: &Running,
        resets_at: Option<String>,
    ) -> Result<(), ActError> {
        let account = &running.account;
        if resets_at.is_none() {
            self.agents.reached_its_limit(account).await;
        }
        let (account_id, agent) = (account.id.clone(), running.agent.clone());
        let (device_id, system_id) = (
            self.instance.device_id.clone(),
            self.instance.system_id.clone(),
        );
        let kept = self.ledger.write(None, move |writing| {
            let known: Option<String> = writing.read(|connection| {
                let known = "SELECT id FROM principals WHERE account_id = ?1 ORDER BY observed_at DESC LIMIT 1";
                first(connection, known, [&account_id], |row| row.get(0)).map_err(ActError::from)
            })?;
            let principal_id = match known {
                Some(known) => known,
                None => {
                    let id = writing.id::<kinds::Principal>()?;
                    writing.insert(&set!("principals";
                        "id" => id.clone(),
                        "agent_id" => agent.id.clone(),
                        "account_id" => account_id.clone(),
                        "device_id" => device_id,
                        "subject_hint" => format!("{} sign-in", agent.name),
                        "auth_mode" => "vendor_cli".to_owned(),
                        "observed_at" => writing.timestamp()?,
                    ))?;
                    id
                }
            };
            let id = writing.id::<kinds::AccountStatus>()?;
            let windows = Json::List(vec![fields! { "kind" => "usage", "resetsAt" if resets_at.clone() }]);
            writing.insert(&set!("account_statuses";
                "id" => id.clone(),
                "principal_id" => principal_id,
                "state" => "limited".to_owned(),
                "windows" => windows.text(),
                "source" => "error".to_owned(),
                "observed_at" => writing.timestamp()?,
            ))?;
            let payload = fields! {
                "agentId" => agent.id.clone(),
                "accountId" => account_id,
                "resetsAt" if resets_at,
            };
            // The account's, which serves every project: on the workspace's log, which every project's screens hear.
            writing.record(&Fact {
                project_id: None,
                aggregate_type: AggregateType::AccountStatus,
                aggregate_id: &id,
                revision: 1,
                kind: "account_status.limited",
                payload,
                actor_id: &system_id,
                command_id: None,
            })?;
            Ok(())
        });
        kept.await
    }

    /// The app's log has each turn's start and end by its ids, never what was said.
    pub(super) fn log_turn_end(&self, running: &Running, turning: &Turning, outcome: &Outcome) {
        let (turn, thread) = (turning.id(), running.thread_id());
        let (session, agent) = (running.session_id.as_str(), running.agent.id.as_str());
        let stop_reason = outcome
            .went
            .ended
            .as_ref()
            .map(|ended| ended.stop_reason.as_str());
        let (state, error_class) = (outcome.state, outcome.error_class);
        if state == "failed" {
            tracing::warn!(
                turn,
                thread,
                session,
                agent,
                state,
                stop_reason,
                error_class,
                "Turn ended"
            );
        } else {
            tracing::info!(
                turn,
                thread,
                session,
                agent,
                state,
                stop_reason,
                "Turn ended"
            );
        }
    }
}
