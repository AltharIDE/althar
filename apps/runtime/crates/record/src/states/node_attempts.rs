//! A node attempt's state (`nodeAttempts.ts`; docs/architecture/05, "Node attempt lifecycle").

use althar_domain::{NODE_ATTEMPT_LIFECYCLE, NodeAttemptState};
use rusqlite::OptionalExtension;
use rusqlite::types::Null;

use super::{Move, MoveFrom};
use crate::ledger::{WriteError, Writing};
use crate::set;

/// An attempt to admit.
#[derive(Clone, Copy, Debug)]
pub struct Admitted<'a> {
    /// Its id.
    pub id: &'a str,
    /// Its project.
    pub project_id: &'a str,
    /// The node it is at.
    pub node_id: &'a str,
    /// Which attempt at it, from 1.
    pub attempt_number: i64,
    /// Its run's attempt.
    pub run_attempt_id: &'a str,
    /// What it is given, as JSON.
    pub input: &'a str,
    /// When.
    pub admitted_at: &'a str,
}

/// A new attempt at a node, admitted, as every attempt starts: never `ready`, which nothing writes yet.
pub fn admit_attempt(writing: &Writing<'_>, attempt: Admitted<'_>) -> Result<(), WriteError> {
    let columns = set!("node_attempts";
        "id" => attempt.id.to_owned(),
        "project_id" => attempt.project_id.to_owned(),
        "node_id" => attempt.node_id.to_owned(),
        "attempt_number" => attempt.attempt_number,
        "run_attempt_id" => attempt.run_attempt_id.to_owned(),
        "controller_generation" => 1,
        "input" => attempt.input.to_owned(),
        "admitted_at" => attempt.admitted_at.to_owned(),
    );
    writing.make(
        &NODE_ATTEMPT_LIFECYCLE,
        "node_attempts",
        NodeAttemptState::Admitted,
        columns,
        "admitAttempt",
    )
}

/// Moves an attempt from wherever it stands: its new revision.
pub fn move_attempt(
    writing: &Writing<'_>,
    attempt_id: &str,
    attempt: Move<NodeAttemptState>,
) -> Result<i64, WriteError> {
    writing.move_there(
        &NODE_ATTEMPT_LIFECYCLE,
        "node_attempts",
        attempt_id,
        attempt,
    )
}

/// Moves an attempt only from where it may stand: its new revision, or none where it stands elsewhere or isn't there.
pub fn move_attempt_from(
    writing: &Writing<'_>,
    attempt_id: &str,
    MoveFrom { from, edge }: MoveFrom<'_, NodeAttemptState>,
) -> Result<Option<i64>, WriteError> {
    writing.move_row(
        &NODE_ATTEMPT_LIFECYCLE,
        "node_attempts",
        attempt_id,
        Some(from),
        edge,
    )
}

/// An attempt a hand-over ended `failed` waits on the person again, as the hand-over failed to carry on: its end is taken
/// back, and its node, failed with it, runs again, unless another attempt of its node took its place or its node moved on
/// meanwhile. Its new revision, or none.
pub fn reopen_attempt(
    writing: &Writing<'_>,
    attempt_id: &str,
    by: &'static str,
) -> Result<Option<i64>, WriteError> {
    let stands: Option<(String, String, Option<String>)> = writing
        .transaction
        .prepare_cached(
            "SELECT a.node_id, a.state, (SELECT state FROM nodes WHERE id = a.node_id) FROM node_attempts a WHERE a.id = ?1",
        )?
        .query_row([attempt_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .optional()?;
    let Some((node_id, _, _)) =
        stands.filter(|(_, state, node)| state == "failed" && node.as_deref() == Some("failed"))
    else {
        return Ok(None);
    };
    let another: bool = writing
        .transaction
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM node_attempts WHERE node_id = ?1 AND id != ?2
              AND state NOT IN ('failed', 'cancelled', 'succeeded'))",
        )?
        .query_row((&node_id, attempt_id), |row| row.get(0))?;
    if another {
        return Ok(None);
    }
    let edge = Move {
        to: NodeAttemptState::WaitingAttention,
        set: set!("node_attempts"; "hold_reason" => Null, "ended_at" => Null),
        by,
    };
    let revision = move_attempt(writing, attempt_id, edge)?;
    writing.change(&node_id, &set!("nodes"; "state" => "running".to_owned()))?;
    Ok(Some(revision))
}
