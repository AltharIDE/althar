//! The step a thread's agent is at (`stepOn`, packages/runtime/src/workflow/runs/runs.ts), and what is asked of the person
//! where its agent went no further, whatever Althar tried (`stalledStep`).

use std::sync::Weak;

use althar_agents::connection::{SessionEvent, Severity};
use althar_agents::failures::Failure;
use althar_record::rusqlite::Connection;
use althar_rt_sessions::stalls::Steps;
use althar_rt_sessions::stalls::watch::GiveUp;
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;

use super::admission::Attempt;
use super::capacity::OnStep;
use super::record::current_run;
use super::service::{Inner, Runs};
use super::stuck_info::StepKind;

/// The step waiting on a thread's agent: the lead's (its work, or settling) on the task's thread, or the review on its own.
pub(super) fn step_on(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<OnStep>, ReadError> {
    let found: Option<(String, String, OnStepRow)> = first(
        connection,
        "SELECT r.task_id, n.node_key, n.id AS node_id, a.id AS attempt_id, a.output, a.input, n.iteration
            FROM threads t
            JOIN runs r ON r.task_id = t.task_id AND r.state = 'running'
            JOIN workflow_executions e ON e.run_id = r.id
            JOIN nodes n ON n.execution_id = e.id
            JOIN node_attempts a ON a.node_id = n.id AND a.state = 'running'
            WHERE t.id = ?1
              AND ((t.kind = 'task' AND n.node_key IN ('implement', 'settle')) OR (t.kind = 'step' AND t.node_key = 'review' AND n.node_key = 'review'))
            ORDER BY a.admitted_at DESC LIMIT 1",
        [thread_id],
        |row| {
            let step = OnStepRow {
                attempt: Attempt {
                    node: row.get(2)?,
                    id: row.get(3)?,
                },
                output: row.get(4)?,
                input: row.get(5)?,
                round: row.get(6)?,
            };
            Ok((row.get(0)?, row.get(1)?, step))
        },
    )?;
    let Some((task, key, row)) = found else {
        return Ok(None);
    };
    Ok(current_run(connection, &task)?.map(|run| OnStep {
        run,
        step: StepKind::of(&key).unwrap_or(StepKind::Implement),
        attempt: row.attempt,
        output: row.output,
        input: row.input,
        round: row.round,
    }))
}

struct OnStepRow {
    attempt: Attempt,
    output: Option<String>,
    input: String,
    round: i64,
}

/// The agent a thread was on last.
pub(super) fn last_agent(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<String>, ReadError> {
    let last = "SELECT agent_id FROM provider_sessions WHERE thread_id = ?1 ORDER BY started_at DESC LIMIT 1";
    first(connection, last, [thread_id], |row| row.get(0))
}

impl Inner {
    /// A step's agent stalled, went round in circles or ran past its budget, beyond what Althar could do: the step needs the
    /// person. False where the thread is on no step.
    async fn stalled(&self, give_up: &GiveUp) -> Result<bool, ActError> {
        let thread = give_up.thread_id.clone();
        let found = self.read(move |connection| {
            Ok((
                step_on(connection, &thread)?,
                last_agent(connection, &thread)?,
            ))
        });
        let (Some(on), agent) = found.await? else {
            return Ok(false);
        };
        let why = give_up.why.as_str();
        let mut asks = on.asks(agent.as_deref(), why, give_up.detail.as_deref());
        if !give_up.tried.is_empty() {
            let tried: Vec<_> = give_up.tried.iter().map(|tried| tried.as_str()).collect();
            asks = asks.with("tried", tried);
        }
        self.stuck(&on.run, Some(&on.attempt.id), asks).await?;
        Ok(true)
    }
}

/// The runs, as what they stand on calls them back: not kept by it, or neither would ever end.
#[derive(Clone)]
pub(super) struct Called(pub Weak<Inner>);

impl Called {
    pub fn runs(&self) -> Option<Runs> {
        self.0.upgrade().map(Runs)
    }
}

impl Steps for Called {
    fn needs_person<'a>(&'a self, give_up: &'a GiveUp) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let Some(runs) = self.runs() else {
                return false;
            };
            match runs.0.stalled(give_up).await {
                Ok(asked) => asked,
                Err(error) => {
                    tracing::warn!(%error, "Could not ask the person about a stalled step");
                    false
                }
            }
        })
    }

    /// An agent that says it is trying its service again, in the middle of its turn, may be waiting on a dead connection, its
    /// turn never ending. Nothing of it is in the record, and a restart looks at every step again, so nothing is owed for it.
    fn heard<'a>(&'a self, event: &'a LiveEvent) -> BoxFuture<'a, ()> {
        if let LiveEvent::Agent { thread_id, event } = event
            && let SessionEvent::AgentFailure {
                severity: Severity::Warning,
                classified,
                ..
            } = event.as_ref()
            && classified.failure == Failure::Transient
            && let Some(runs) = self.runs()
        {
            runs.reconnecting(thread_id, &classified.message);
        }
        Box::pin(async {})
    }
}
