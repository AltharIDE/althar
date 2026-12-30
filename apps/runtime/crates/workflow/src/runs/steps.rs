//! A step of a run as it begins, is kept and ends, each in its caller's transaction (`started`, `keeps`, `ended`, `running`,
//! `result`, `ends` and `unstuck`, packages/runtime/src/workflow/runs/runs.ts). What a stop or another attempt took over
//! meanwhile is left as it is.

use althar_domain::{AggregateType, AttentionState, NodeAttemptState, RunState};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::states::node_attempts::move_attempt;
use althar_record::states::runs::move_run;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::admission::Attempt;
use super::record::Run;

/// An attempt's state, by its id; none where it isn't there.
pub(crate) fn attempt_state(
    connection: &Connection,
    id: &str,
) -> Result<Option<String>, ReadError> {
    let state = "SELECT state FROM node_attempts WHERE id = ?1";
    first(connection, state, [id], |row| row.get(0))
}

/// Whether an attempt goes on, or waits to.
pub(super) fn is_open(connection: &Connection, id: &str) -> Result<bool, ReadError> {
    let state = attempt_state(connection, id)?;
    let open = matches!(
        state.as_deref(),
        Some("admitted" | "running" | "held" | "waiting_attention")
    );
    Ok(open)
}

/// How an attempt stands once its agent is in its session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Started {
    Running,
    /// Its run was stopped, or abandoned, while its agent started: that agent is to be stopped.
    Stopped,
    /// It ended meanwhile, as one whose agent reported in its first turn, and stays as it ended.
    Past,
}

/// The attempt a run is at.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(dead_code, reason = "for what a turn’s end leads to, which comes next")]
pub(super) struct Now {
    pub attempt: Attempt,
    pub key: String,
    pub iteration: i64,
    pub input: String,
}

impl Run {
    pub(crate) fn reads_going(&self, writing: &Writing<'_>) -> Result<bool, ActError> {
        writing.read(|connection| self.is_going(connection).map_err(ActError::from))
    }

    pub(crate) fn state_of(
        &self,
        writing: &Writing<'_>,
        attempt: &str,
    ) -> Result<Option<String>, ActError> {
        writing.read(|connection| attempt_state(connection, attempt).map_err(ActError::from))
    }

    /// Whether a step's agent is at work, or about to be: starting, or its folder looked at again while it waits for its
    /// checkout; or, let go on (`carried_on`), still as it waited on the person.
    pub(super) fn is_at_work(
        &self,
        writing: &Writing<'_>,
        attempt: &str,
        carried_on: bool,
    ) -> Result<bool, ActError> {
        let at_work = "SELECT 1 FROM node_attempts WHERE id = ?1
          AND (state IN ('admitted', 'running') OR (state = 'held' AND hold_reason = 'checkout') OR (?2 AND state = 'waiting_attention'))";
        writing.read(|connection| {
            let one = first(connection, at_work, (attempt, carried_on), |_| Ok(()));
            one.map(|one| one.is_some()).map_err(ActError::from)
        })
    }

    /// Its task's thread.
    pub(crate) fn at(&self) -> At {
        At::of(&self.project, &self.thread)
    }

    pub(crate) fn say(&self, writing: &Writing<'_>, said: &Content) -> Result<(), ActError> {
        add_item(writing, &self.at(), said).map(drop)
    }

    pub(crate) fn record(
        &self,
        writing: &Writing<'_>,
        actor: &str,
        (of, id, revision): (AggregateType, &str, i64),
        (kind, payload): (&'static str, Json),
    ) -> Result<(), ActError> {
        writing.record(&Fact {
            project_id: Some(&self.project),
            aggregate_type: of,
            aggregate_id: id,
            revision,
            kind,
            payload,
            actor_id: actor,
            command_id: None,
        })?;
        Ok(())
    }

    /// Whether a step's report can still be kept: its run goes on, on the attempt it was read from, and the step's attempt still
    /// waits for it. One that can't is kept out of the run and said in the record, as from an agent that worked on while its task
    /// was stopped and resumed.
    #[expect(dead_code, reason = "for what a turn’s end leads to, which comes next")]
    pub(super) fn keeps(
        &self,
        writing: &Writing<'_>,
        actor: &str,
        attempt_id: &str,
        report: Json,
    ) -> Result<bool, ActError> {
        let (state, output) = writing.read(|connection| {
            let kept = "SELECT state, output FROM node_attempts WHERE id = ?1";
            let kept = first(connection, kept, [attempt_id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
            Ok::<(String, Option<String>), ActError>(kept.unwrap_or_default())
        })?;
        let waits = matches!(state.as_str(), "admitted" | "running" | "waiting_attention");
        if self.reads_going(writing)? && waits {
            return Ok(true);
        }
        let revision = writing.change(attempt_id, &set!("node_attempts"; "output" => output))?;
        let of = (AggregateType::NodeAttempt, attempt_id, revision);
        self.record(writing, actor, of, ("node_attempt.report_dropped", report))?;
        Ok(false)
    }

    /// An attempt now runs in a session, unless it can't any more. `fresh` clears what it had said, for one reminded afresh.
    pub(super) fn started(
        &self,
        writing: &Writing<'_>,
        actor: &str,
        (attempt_id, session_id): (&str, &str),
        fresh: bool,
    ) -> Result<Started, ActError> {
        let state = self.state_of(writing, attempt_id)?;
        let state = match state.as_deref() {
            None | Some("cancelled") => return Ok(Started::Stopped),
            Some(state) => state,
        };
        if !self.reads_going(writing)? {
            return Ok(Started::Stopped);
        }
        if !matches!(state, "admitted" | "running" | "waiting_attention" | "held") {
            return Ok(Started::Past);
        }
        // One that waited, for a place or a reset, starts with nothing said yet.
        let afresh = fresh || matches!(state, "held" | "admitted");
        let set = set!("node_attempts";
            "hold_reason" => None::<String>,
            "provider_session_id" => session_id.to_owned(),
            "started_at" => writing.timestamp()?,
            "output" if afresh.then_some(None::<String>),
        );
        let runs = Move {
            to: NodeAttemptState::Running,
            set,
            by: "Runs.started",
        };
        let revision = move_attempt(writing, attempt_id, runs)?;
        let of = (AggregateType::NodeAttempt, attempt_id, revision);
        self.record(writing, actor, of, ("node_attempt.running", fields! {}))?;
        Ok(Started::Running)
    }

    /// Ends an attempt and its node, with what it reported.
    #[expect(dead_code, reason = "for what a turn’s end leads to, which comes next")]
    pub(super) fn ended(
        &self,
        writing: &Writing<'_>,
        actor: &str,
        attempt: &Attempt,
        (to, output): (NodeAttemptState, Json),
    ) -> Result<(), ActError> {
        let over = Move {
            to,
            set: set!("node_attempts"; "output" => output.text(), "ended_at" => writing.timestamp()?),
            by: "Runs.ended",
        };
        let revision = move_attempt(writing, &attempt.id, over)?;
        let state = to.as_str().to_owned();
        writing.change(&attempt.node, &set!("nodes"; "state" => state))?;
        let kind = match to {
            NodeAttemptState::Failed => "node_attempt.failed",
            _ => "node_attempt.succeeded",
        };
        let of = (AggregateType::NodeAttempt, attempt.id.as_str(), revision);
        self.record(writing, actor, of, (kind, output))
    }

    /// The attempt running now, at one of these steps.
    #[expect(dead_code, reason = "for what a turn’s end leads to, which comes next")]
    pub(super) fn running(
        &self,
        connection: &Connection,
        keys: &[&str],
    ) -> Result<Option<Now>, ReadError> {
        let found = rows(
            connection,
            "SELECT a.id, a.node_id, n.node_key, n.iteration, a.input FROM node_attempts a JOIN nodes n ON n.id = a.node_id
            WHERE n.execution_id = ?1 AND a.state IN ('admitted', 'running', 'waiting_attention')
            ORDER BY a.admitted_at DESC",
            [&self.execution],
            |row| {
                Ok(Now {
                    attempt: Attempt {
                        id: row.get(0)?,
                        node: row.get(1)?,
                    },
                    key: row.get(2)?,
                    iteration: row.get(3)?,
                    input: row.get(4)?,
                })
            },
        )?;
        let mut found = found.into_iter();
        Ok(found.find(|one| keys.contains(&one.key.as_str())))
    }

    /// It is over: its task is ready for the person, or stopped. Not where its task's stop suspended it meanwhile, when it waits
    /// to be resumed.
    pub(crate) fn ends(
        &self,
        writing: &Writing<'_>,
        actor: &str,
        to: RunState,
    ) -> Result<(), ActError> {
        if !self.reads_going(writing)? {
            return Ok(());
        }
        let at = writing.timestamp()?;
        let state = to.as_str().to_owned();
        let over = set!("run_attempts"; "state" => state.clone(), "ended_at" => at.clone());
        writing.change(&self.attempt, &over)?;
        let over = set!("workflow_executions"; "state" => state, "ended_at" => at.clone());
        writing.change(&self.execution, &over)?;
        let over = Move {
            to,
            set: set!("runs"; "ended_at" => at),
            by: "Runs.ends",
        };
        let revision = move_run(writing, &self.id, over)?;
        let kind = match to {
            RunState::Failed => "run.failed",
            RunState::Cancelled => "run.cancelled",
            _ => "run.succeeded",
        };
        let of = (AggregateType::Run, self.id.as_str(), revision);
        self.record(writing, actor, of, (kind, fields! {}))
    }

    /// A step that went on after all needs the person no longer: its call is withdrawn.
    pub(crate) fn unstuck(&self, writing: &Writing<'_>, actor: &str) -> Result<(), ActError> {
        let open: Vec<String> = writing.read(|connection| {
            let open = "SELECT id FROM attention_requests WHERE task_id = ?1 AND kind = 'stuck' AND state = 'open'";
            rows(connection, open, [&self.task], |row| row.get(0)).map_err(ActError::from)
        })?;
        for call in open {
            let withdraw = Move {
                to: AttentionState::Withdrawn,
                set: set!("attention_requests";),
                by: "Runs.unstuck",
            };
            let revision = move_attention(writing, &call, withdraw)?;
            let of = (AggregateType::AttentionRequest, call.as_str(), revision);
            let withdrawn = ("attention_request.withdrawn", fields! {});
            self.record(writing, actor, of, withdrawn)?;
        }
        Ok(())
    }
}
