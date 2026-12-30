//! What Try again reads of a thread (packages/runtime/src/sessions/retries.ts): how its last turn or start ended, and whose
//! words it would say again.

use althar_record::json::Json;
use althar_record::rusqlite::{Connection, params};
use althar_rt_store::ReadError;
use althar_rt_store::items::said_items::UNREAD;
use althar_rt_store::reads::first;

use crate::briefs::compact::COMPACT;

/// The person's own words: said from their window, or from a paired device.
pub const THEIRS: &str = "(a.kind = 'person' AND i.sender_kind IN ('window', 'paired_device'))";

/// Whether what a turn (`d`) was asked is no longer its own to go on with: all of it went back to the queue, which asks for
/// itself, or was taken back from there. False for one whose request came with its brief, with nothing said in it.
pub fn went_back() -> String {
    format!(
        "(
      EXISTS (SELECT 1 FROM turn_delivery_inputs di WHERE di.delivery_id = d.id)
      AND NOT EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN user_inputs u ON u.id = di.user_input_id
        WHERE di.delivery_id = d.id AND u.state NOT IN {UNREAD}))"
    )
}

/// Whether the person interrupted a turn (`d`), so nothing is left of it to go on with: one cut short any other way, by
/// Althar or its session going, is. Kept with the turn's end; an earlier release kept only the thread's line of it.
const STOPPED_BY_PERSON: &str = "(d.state = 'interrupted' AND (
      EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'turn_delivery' AND e.aggregate_id = d.id
        AND e.type = 'turn_delivery.interrupted' AND e.payload ->> '$.stoppedBy' = 'person')
      OR EXISTS (SELECT 1 FROM thread_items i WHERE i.delivery_id = d.id AND i.kind = 'notice' AND i.content ->> '$.role' = 'interrupted')))";

/// A thread's last turn the person hasn't undone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastTurn {
    pub id: String,
    pub state: String,
    /// Whether it is its thread's own work, which a chat goes on with: not a compaction, nor one whose words went back, nor
    /// a goal's own round, nor one the person interrupted.
    pub own: bool,
}

impl LastTurn {
    /// Whether there is anything of it to go on with.
    pub fn goes_on(&self) -> bool {
        self.own && self.state != "completed"
    }
}

/// The thread's last turn; none where it had none, or all were undone.
pub fn last_turn(connection: &Connection, thread_id: &str) -> Result<Option<LastTurn>, ReadError> {
    let last = format!(
        "SELECT d.id, d.state,
          NOT (d.prompt IS ?2 OR {back} OR d.goal_round = 1 OR {STOPPED_BY_PERSON}) AS own
        FROM turn_deliveries d
        WHERE d.thread_id = ?1 AND d.undone_at IS NULL ORDER BY d.requested_at DESC, d.rowid DESC LIMIT 1",
        back = went_back()
    );
    first(connection, &last, [thread_id, COMPACT], |row| {
        Ok(LastTurn {
            id: row.get(0)?,
            state: row.get(1)?,
            own: row.get(2)?,
        })
    })
}

/// What a thread's agent was last started on, where the start failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedStart {
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Whether it is still the last that happened there: no other session started since, and no turn was asked for.
    pub stands: bool,
}

/// What the thread's last start that failed was started on, as its notice says.
pub fn failed_start_of(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<FailedStart>, ReadError> {
    let said = "SELECT json_extract(i.content, '$.startFailed'),
          NOT EXISTS (SELECT 1 FROM provider_sessions s WHERE s.thread_id = i.thread_id AND s.started_at > i.created_at)
          AND NOT EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.thread_id = i.thread_id AND d.requested_at > i.created_at)
        FROM thread_items i
        WHERE i.thread_id = ?1 AND i.kind = 'notice' AND json_extract(i.content, '$.startFailed') IS NOT NULL
        ORDER BY i.sequence DESC LIMIT 1";
    let said: Option<(String, bool)> = first(connection, said, [thread_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let Some((said, stands)) = said else {
        return Ok(None);
    };
    let Ok(started) = Json::parse(&said) else {
        return Ok(None);
    };
    let of = |name: &str| started.text_of(name).map(str::to_owned);
    Ok(of("agentId").map(|agent_id| FailedStart {
        agent_id,
        model: of("model"),
        effort: of("effort"),
        stands,
    }))
}

/// Whether its last turn failed with nothing the person said in it or waiting.
pub fn retries_nothing_of_theirs(
    connection: &Connection,
    thread_id: &str,
) -> Result<bool, ReadError> {
    let failed = last_turn(connection, thread_id)?.filter(|last| last.state == "failed");
    let Some(last) = failed else {
        return Ok(false);
    };
    let theirs = format!(
        "SELECT 1 FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
        WHERE i.thread_id = ?1 AND {THEIRS} AND (i.state = 'queued'
          OR i.id IN (SELECT user_input_id FROM turn_delivery_inputs WHERE delivery_id = ?2)) LIMIT 1"
    );
    let theirs: Option<i64> = first(connection, &theirs, params![thread_id, last.id], |row| {
        row.get(0)
    })?;
    Ok(theirs.is_none())
}
