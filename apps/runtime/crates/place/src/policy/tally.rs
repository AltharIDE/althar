//! How each kind of ask and refusal went (packages/runtime/src/policy/permissions/tally.ts; ADR-071), for the project's
//! rules: over the last days, how often a kind asked the person and they allowed it, how often it was refused, and how
//! often the agent then worked around one it wasn't allowed. A kind that mostly gets worked around is one the person can
//! drop.
//!
//! An ask is a permission card (its kind in the card's `counted`); a refusal is a decision the rules or the coordinator
//! made against a request no one was asked about, or one the boundary made itself, which no rule saw, kept in
//! `tool_call_stops`. Worked around: the agent's turn went on, and a call it made after the one it wasn't allowed
//! completed, found among that turn's calls, never every call after it in the thread. Read from the record each time, every
//! read found by an index.

use althar_domain::Timestamp;
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_wire::generated::{KindTally, TallyKind};
use althar_wire::wire::Float;
use serde::Deserialize;
use serde_json::{Map, Value};

/// How many days back it counts (`TALLY_DAYS`).
pub const TALLY_DAYS: i64 = 14;

/// Each kind that asked or was refused in a project lately, the most first, as of `now` in milliseconds.
pub fn tally_of(
    connection: &Connection,
    project_id: &str,
    now: i64,
) -> Result<Vec<KindTally>, ReadError> {
    let since = Timestamp::from_millis(now - TALLY_DAYS * 24 * 60 * 60 * 1000)
        .map_err(|error| ReadError::Unreadable {
            what: "the time now".to_owned(),
            reason: error.to_string(),
        })?
        .to_string();
    let counted: Vec<Option<KindTally>> = rows(
        connection,
        "WITH counted AS (
        SELECT json_extract(a.payload, '$.counted') AS kind, 1 AS asked, d.outcome = 'allow' AS allowed, 0 AS refused,
          d.outcome AS outcome, p.provider_session_id AS session, p.tool_call_id AS call
        FROM attention_requests a
        JOIN permission_requests p ON p.id = a.permission_request_id
        LEFT JOIN decisions d ON d.permission_request_id = p.id
        WHERE a.project_id = ?1 AND a.kind = 'permission' AND a.created_at >= ?2
          AND json_extract(a.payload, '$.counted') IS NOT NULL
        UNION ALL
        SELECT d.kind, 0, 0, 1, d.outcome, p.provider_session_id, p.tool_call_id
        FROM decisions d
        JOIN permission_requests p ON p.id = d.permission_request_id
        WHERE d.project_id = ?1 AND d.decided_at >= ?2 AND d.outcome = 'reject' AND d.kind IS NOT NULL
          AND NOT EXISTS (SELECT 1 FROM attention_requests a WHERE a.permission_request_id = p.id)
        UNION ALL
        SELECT s.kind, 0, 0, 1, 'reject', i.provider_session_id, i.tool_call_id
        FROM tool_call_stops s JOIN thread_items i ON i.id = s.item_id
        WHERE s.project_id = ?1 AND s.created_at >= ?2
      )
      SELECT kind, sum(asked) AS asked, sum(coalesce(allowed, 0)) AS allowed, sum(refused) AS refused,
        sum(coalesce(outcome, '') <> 'allow' AND EXISTS (
          SELECT 1 FROM thread_items item
          JOIN thread_items later ON later.delivery_id = item.delivery_id AND later.kind = 'tool_call'
            AND +later.thread_id = item.thread_id AND +later.sequence > item.sequence
          WHERE item.provider_session_id = counted.session AND item.tool_call_id = counted.call
            AND json_extract(later.content, '$.status') = 'completed'
        )) AS worked_around
      FROM counted
      GROUP BY kind
      ORDER BY asked + refused DESC, kind",
        (project_id, &since),
        |row| {
            // A kind this version doesn't know isn't counted.
            let kind: Option<String> = row.get(0)?;
            let read = |kind: String| TallyKind::deserialize(Value::String(kind)).ok();
            let Some(kind) = kind.and_then(read) else {
                return Ok(None);
            };
            let count = |at| Ok::<_, althar_record::rusqlite::Error>(Float(row.get(at)?));
            Ok(Some(KindTally {
                kind,
                asked: count(1)?,
                allowed: count(2)?,
                refused: count(3)?,
                worked_around: count(4)?,
                extra: Map::new(),
            }))
        },
    )?;
    Ok(counted.into_iter().flatten().collect())
}
