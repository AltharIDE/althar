//! Where a task's latest run stands as its card says it (packages/runtime/src/workflow/runs/runRecords.ts): whether it
//! waits before its first step, and when a change of its reviewer would take effect.

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;
use serde_json::Value;

use crate::json::{parse, text};

/// How a run that has done one thing waits: its one attempt, Implement, held to start.
pub struct BeforeStart {
    /// Held for a place or its checkout, nothing of it begun: its plan can still change (`planWaits`).
    pub waits: bool,
    /// And no agent was on it, so it can be held, out of the line (`beforeFirstStep`).
    pub holdable: bool,
}

pub fn before_start(connection: &Connection, task_id: &str) -> Result<BeforeStart, ReadError> {
    // Its step, its state, why it is held, what it left, and its session.
    type Attempt = (
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let attempts: Vec<Attempt> = rows(
        connection,
        "SELECT n.node_key, a.state, a.hold_reason, a.output, a.provider_session_id AS session FROM runs r
      JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id JOIN node_attempts a ON a.node_id = n.id
      WHERE r.id = (SELECT id FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1) AND r.state = 'running'",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    )?;
    let [(node_key, state, reason, output, session)] = attempts.as_slice() else {
        return Ok(BeforeStart {
            waits: false,
            holdable: false,
        });
    };
    let waits = node_key == "implement"
        && state == "held"
        && matches!(reason.as_deref(), Some("machine_busy" | "checkout"))
        && starts(output.as_deref());
    Ok(BeforeStart {
        waits,
        holdable: waits && session.is_none(),
    })
}

/// How a waiting step starts, and since when it waits; one that doesn't read carries on as after a restart (`waitingOf`).
pub fn waiting(output: Option<&str>) -> (String, Option<String>) {
    let kept = output.map_or(Value::Null, parse);
    let since = kept.get("since").and_then(Value::as_str);
    let place = kept.get("place").filter(|place| place.is_object());
    match (since, place) {
        (Some(since), Some(place)) => (text(place, "how").to_owned(), Some(since.to_owned())),
        _ => ("restart".to_owned(), None),
    }
}

fn starts(output: Option<&str>) -> bool {
    waiting(output).0 == "start"
}

/// Where a task's reviewer stands to change (`reviewerChange`).
pub fn reviewer_change(connection: &Connection, task_id: &str) -> Result<&'static str, ReadError> {
    let latest: Option<(String, String)> = first(
        connection,
        "SELECT r.state, e.id AS execution_id FROM runs r JOIN workflow_executions e ON e.run_id = r.id
      WHERE r.task_id = ?1 ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    // Its first step not begun: nothing of its review has.
    let Some((state, execution)) = latest else {
        return Ok("now");
    };
    let is_there = |sql: &str| -> Result<bool, ReadError> {
        Ok(first(connection, sql, [&execution], |_| Ok(()))?.is_some())
    };
    // A review that really ran, or is under way: not one skipped by the person or never planned.
    let ran = is_there(
        "SELECT 1 AS one FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      WHERE n.execution_id = ?1 AND n.node_key = 'review'
        AND NOT (a.state = 'cancelled' AND coalesce(json_extract(a.output, '$.skipped'), 0) = 1)
        AND a.state NOT IN ('ready', 'superseded') LIMIT 1",
    )?;
    if state != "running" && state != "suspended" {
        // Its run over: its review is done where one ran, and another reads what ships next.
        return Ok(if ran { "next_ship" } else { "now" });
    }
    // Its review passed, or its run went on to its ending without another round: done, though the run still publishes.
    let finished = is_there(
        "SELECT 1 AS one FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      WHERE n.execution_id = ?1 AND n.node_key = 'review' AND a.state = 'succeeded'
        AND (json_extract(a.output, '$.verdict') = 'pass' OR json_extract(a.output, '$.findings') = 0) LIMIT 1",
    )? || (ran
        && is_there("SELECT 1 AS one FROM nodes n WHERE n.execution_id = ?1 AND n.node_key = 'publish' LIMIT 1")?);
    if finished {
        return Ok("next_ship");
    }
    let under = is_there(
        "SELECT 1 AS one FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      WHERE n.execution_id = ?1 AND n.node_key = 'review'
        AND a.state IN ('admitted', 'running', 'waiting_attention', 'held') LIMIT 1",
    )?;
    Ok(if under { "next_round" } else { "now" })
}
