//! A run that has begun nothing, its one step waiting for a place or its checkout (packages/runtime/src/workflow/runs/runs.ts,
//! `changeWaiting` and `unstart`): its plan can still change under it, and it can be taken back whole.

use althar_domain::{AggregateType, AttentionState, NodeAttemptState, RunState};
use althar_record::json::Json;
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::states::node_attempts::move_attempt;
use althar_record::states::runs::move_run;
use althar_record::{Fact, Writing, fields, set, sql};
use althar_rt_read::standing::before_start;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, ReadError};

use super::record::{Planned, Run, current_run, implement_of, steps_of};
use super::waiting::{Waiting, starts_on};

/// Who changes a run, for what it records.
struct By<'a> {
    run: &'a Run,
    actor_id: &'a str,
}

impl By<'_> {
    fn fact(
        &self,
        writing: &Writing<'_>,
        (of, id, revision): (AggregateType, &str, i64),
        (kind, payload): (&'static str, Json),
    ) -> Result<(), ActError> {
        writing.record(&Fact {
            project_id: Some(&self.run.project),
            aggregate_type: of,
            aggregate_id: id,
            revision,
            kind,
            payload,
            actor_id: self.actor_id,
            command_id: None,
        })?;
        Ok(())
    }

    /// A lead picked for its first step while that waits is let go of: the one its plan names now leads it.
    fn forgets_the_picked(&self, writing: &Writing<'_>) -> Result<(), ActError> {
        let held: Vec<(String, Option<String>)> = writing.read(|connection| {
            let held = "SELECT a.id, a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id
              WHERE n.execution_id = ?1 AND a.state = 'held'";
            let row = |row: &althar_record::rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
            rows(connection, held, [&self.run.execution], row).map_err(ActError::from)
        })?;
        for (attempt, output) in held {
            let waits = Waiting::read(output.as_deref(), "");
            if waits.how() != "start" || waits.place.get("lead").is_none() {
                continue;
            }
            let Some(mut kept) = output.and_then(|output| Json::parse(&output).ok()) else {
                continue;
            };
            kept.set_before("place", starts_on(None), &[]);
            let columns = set!("node_attempts"; "output" => kept.text());
            writing.change(&attempt, &columns)?;
        }
        Ok(())
    }

    /// What the run asked of the person no longer waits on them.
    fn withdraws(
        &self,
        writing: &Writing<'_>,
        calls: Vec<String>,
        by: &'static str,
    ) -> Result<(), ActError> {
        for call in calls {
            let withdrawn = Move {
                to: AttentionState::Withdrawn,
                set: set!("attention_requests";),
                by,
            };
            let revision = move_attention(writing, &call, withdrawn)?;
            let of = (AggregateType::AttentionRequest, call.as_str(), revision);
            self.fact(writing, of, ("attention_request.withdrawn", fields! {}))?;
        }
        Ok(())
    }
}

/// Changes the plan a run carries out while its first step waits, nothing of it begun: whether it did.
pub fn change_waiting(
    writing: &Writing<'_>,
    task_id: &str,
    parameters: &Json,
    actor_id: &str,
) -> Result<bool, ActError> {
    let run = writing.read(|connection| {
        let waits = before_start(connection, task_id)?.waits;
        let run = if waits {
            current_run(connection, task_id)?
        } else {
            None
        };
        Ok::<_, ActError>(run)
    })?;
    let Some(run) = &run else {
        return Ok(false);
    };
    let by = By { run, actor_id };
    let columns = set!("runs"; "parameters" => parameters.text());
    let revision = writing.change(&run.id, &columns)?;
    let of = (AggregateType::Run, run.id.as_str(), revision);
    by.fact(writing, of, ("run.plan_changed", fields! {}))?;
    // Moved to a worktree, what was asked about its checkout no longer stands (ADR-091).
    if parameters
        .text_of("worksIn")
        .is_none_or(|place| place == "worktree")
    {
        let open: Vec<String> = writing.read(|connection| {
            let open = "SELECT id FROM attention_requests WHERE task_id = ?1 AND kind = 'checkout' AND state = 'open'";
            rows(connection, open, [task_id], |row| row.get(0)).map_err(ActError::from)
        })?;
        by.withdraws(writing, open, "Runs.changeWaiting")?;
    }
    // Its first step starts on the lead the plan now names, as admitted.
    if let Some(implement) = implement_of(&steps_of(parameters)) {
        // Another lead named in the plan comes before one picked for the step while it waited.
        if Planned::of(implement) != run.steps()?.implement {
            by.forgets_the_picked(writing)?;
        }
        writing.run(
            sql!("UPDATE nodes SET config = ?1 WHERE execution_id = ?2 AND node_key = 'implement'"),
            (implement.text(), &run.execution),
        )?;
    }
    Ok(true)
}

/// An attempt of the run's not over yet.
struct Left {
    id: String,
    node: String,
    output: Option<String>,
}

/// Takes back a run that has begun nothing, as the person held its plan: its waiting step is cancelled, so it leaves the line,
/// and the run ends detached from its plan, which can make another when it is started. Whether it was taken back.
pub fn unstart(writing: &Writing<'_>, task_id: &str, actor_id: &str) -> Result<bool, ActError> {
    let run = writing.read(|connection| {
        let holdable = before_start(connection, task_id)?.holdable;
        let run = if holdable {
            current_run(connection, task_id)?
        } else {
            None
        };
        Ok::<_, ActError>(run)
    })?;
    let Some(run) = &run else {
        return Ok(false);
    };
    let by = By { run, actor_id };
    let at = writing.timestamp()?;
    let (attempts, calls) = writing.read(|connection| {
        let left: Vec<Left> = rows(
            connection,
            "SELECT a.id, a.node_id, a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id
              WHERE n.execution_id = ?1
                AND a.state IN ('ready', 'admitted', 'running', 'waiting_attention', 'verifying', 'held', 'reconciling')",
            [&run.execution],
            |row| {
                Ok(Left {
                    id: row.get(0)?,
                    node: row.get(1)?,
                    output: row.get(2)?,
                })
            },
        )?;
        let calls = "SELECT id FROM attention_requests WHERE task_id = ?1 AND kind IN ('checkout', 'stuck') AND state = 'open'";
        let calls: Vec<String> = rows(connection, calls, [task_id], |row| row.get(0))?;
        Ok::<_, ActError>((left, calls))
    })?;
    for attempt in attempts {
        let mut output = match &attempt.output {
            Some(output) => Json::parse(output)
                .map_err(|error| ReadError::unreadable("what a step waits for", error))?,
            None => fields! {},
        };
        output.set_before("stopped", true, &[]);
        let cancelled = Move {
            to: NodeAttemptState::Cancelled,
            set: set!("node_attempts";
                "hold_reason" => None::<String>,
                "output" => output.text(),
                "ended_at" => at.clone(),
            ),
            by: "Runs.unstart",
        };
        let revision = move_attempt(writing, &attempt.id, cancelled)?;
        let node = set!("nodes"; "state" => "cancelled".to_owned());
        writing.change(&attempt.node, &node)?;
        let of = (AggregateType::NodeAttempt, attempt.id.as_str(), revision);
        let payload = fields! { "stopped" => true, "why" => "held" };
        by.fact(writing, of, ("node_attempt.cancelled", payload))?;
    }
    by.withdraws(writing, calls, "Runs.unstart")?;
    let ended = set!("run_attempts"; "state" => "interrupted".to_owned(), "ended_at" => at.clone());
    writing.change(&run.attempt, &ended)?;
    let ended =
        set!("workflow_executions"; "state" => "cancelled".to_owned(), "ended_at" => at.clone());
    writing.change(&run.execution, &ended)?;
    // Detached from its plan, which waits to be started: a start makes its run anew.
    let ended = Move {
        to: RunState::Cancelled,
        set: set!("runs"; "ended_at" => at, "plan_id" => None::<String>),
        by: "Runs.unstart",
    };
    let revision = move_run(writing, &run.id, ended)?;
    let of = (AggregateType::Run, run.id.as_str(), revision);
    by.fact(writing, of, ("run.cancelled", fields! { "why" => "held" }))?;
    Ok(true)
}
