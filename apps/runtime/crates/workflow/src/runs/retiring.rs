//! A run that goes no further, ended (`retireRun`, packages/runtime/src/workflow/runs/strandedShips.ts).

use althar_domain::{AggregateType, AttentionState, NodeAttemptState, RunState};
use althar_record::json::Json;
use althar_record::rusqlite::{Params, Row};
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::states::node_attempts::move_attempt;
use althar_record::states::runs::move_run;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, ReadError};

/// Ends a run, its task and its project beside it, with its steps not over and what they asked the person. `why` is said of
/// each.
pub(crate) fn retire_run(
    writing: &Writing<'_>,
    (run, task, project): (&str, &str, &str),
    why: &Json,
    actor: &str,
    by: &'static str,
) -> Result<(), ActError> {
    let record =
        |(aggregate_type, aggregate_id, revision): (AggregateType, &str, i64), kind, payload| {
            writing.record(&Fact {
                project_id: Some(project),
                aggregate_type,
                aggregate_id,
                revision,
                kind,
                payload,
                actor_id: actor,
                command_id: None,
            })?;
            Ok::<_, ActError>(())
        };
    let at = writing.timestamp()?;
    let left: Vec<(String, String, Option<String>)> = listed(
        writing,
        "SELECT a.id, a.node_id, a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id
  JOIN workflow_executions e ON e.id = n.execution_id WHERE e.run_id = ?1
    AND a.state NOT IN ('succeeded', 'failed', 'cancelled', 'superseded')",
        [run],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    for (attempt, node, output) in left {
        let cancel = Move {
            to: NodeAttemptState::Cancelled,
            set: set!("node_attempts";
                "hold_reason" => None::<String>,
                "output" => ended_output(output.as_deref(), why)?,
                "ended_at" => at.to_owned()),
            by,
        };
        let revision = move_attempt(writing, &attempt, cancel)?;
        writing.change(&node, &set!("nodes"; "state" => "cancelled".to_owned()))?;
        let of = (AggregateType::NodeAttempt, attempt.as_str(), revision);
        let why = marked(fields! { "stopped" => true }, why);
        record(of, "node_attempt.cancelled", why)?;
    }
    let calls: Vec<String> = listed(
        writing,
        "SELECT id FROM attention_requests WHERE task_id = ?1
  AND state = 'open' AND node_attempt_id IN (SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
    JOIN workflow_executions e ON e.id = n.execution_id WHERE e.run_id = ?2)",
        [task, run],
        |row| row.get(0),
    )?;
    for call in calls {
        let withdraw = Move {
            to: AttentionState::Withdrawn,
            set: set!("attention_requests";),
            by,
        };
        let revision = move_attention(writing, &call, withdraw)?;
        let of = (AggregateType::AttentionRequest, call.as_str(), revision);
        record(of, "attention_request.withdrawn", why.clone())?;
    }
    let active = "SELECT id FROM run_attempts WHERE run_id = ?1 AND state = 'active'";
    for one in listed(writing, active, [run], |row| row.get::<_, String>(0))? {
        let ended =
            set!("run_attempts"; "state" => "interrupted".to_owned(), "ended_at" => at.to_owned());
        writing.change(&one, &ended)?;
    }
    let executions = "SELECT id FROM workflow_executions WHERE run_id = ?1";
    for one in listed(writing, executions, [run], |row| row.get::<_, String>(0))? {
        let ended = set!("workflow_executions"; "state" => "cancelled".to_owned(), "ended_at" => at.to_owned());
        writing.change(&one, &ended)?;
    }
    let cancel = Move {
        to: RunState::Cancelled,
        set: set!("runs"; "ended_at" => at.to_owned()),
        by,
    };
    let revision = move_run(writing, run, cancel)?;
    let of = (AggregateType::Run, run, revision);
    record(of, "run.cancelled", why.clone())
}

fn listed<T>(
    writing: &Writing<'_>,
    query: &'static str,
    of: impl Params,
    row: impl FnMut(&Row<'_>) -> althar_record::rusqlite::Result<T>,
) -> Result<Vec<T>, ActError> {
    writing.read(|connection| rows(connection, query, of, row).map_err(ActError::from))
}

fn marked(mut kept: Json, why: &Json) -> Json {
    for (name, value) in why.fields().unwrap_or_default() {
        kept.set_before(name, value.clone(), &[]);
    }
    kept
}

/// What a step kept of its output, with the marks that say why it ended.
fn ended_output(output: Option<&str>, why: &Json) -> Result<String, ActError> {
    let unreadable = |error| ReadError::unreadable("a step’s output", error);
    let mut kept = Json::parse(output.unwrap_or("{}")).map_err(unreadable)?;
    if kept.fields().is_none() {
        kept = Json::Fields(Vec::new());
    }
    kept.set_before("stopped", true, &[]);
    Ok(marked(kept, why).text())
}
