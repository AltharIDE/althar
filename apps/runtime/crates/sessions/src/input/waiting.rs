//! What waits in a thread's line, as the record says it (packages/runtime/src/sessions/input/waiting.ts): what the person
//! stopped, what they said after, and what a turn may have given its agent already. A launch reads all of it here, so what was
//! held in one is held in the next. Each is SQL of `i`, a row of `user_inputs`.

use althar_domain::AggregateType;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

/// When it was last said: accepted, or let go or put back in line since by the person, as their Try again does. The record's
/// place, to hold against another's.
pub const SAID: &str = "(SELECT coalesce(max(fi.sequence), 0) FROM record_events fi
    WHERE fi.aggregate_type = 'user_input' AND fi.aggregate_id = i.id
      AND (fi.type IN ('user_input.accepted', 'user_input.interrupt_requested', 'user_input.released')
        OR (fi.type = 'user_input.requeued' AND fi.actor_id IN (SELECT pa.id FROM actors pa WHERE pa.kind = 'person'))))";

/// Whether the thread was stopped as it waited, after `since`, a place in the record: no launch starts an agent on it, until
/// it is said again. Whoever starts one gives it all the same.
#[must_use]
pub fn stopped(since: &str) -> String {
    format!(
        "((SELECT coalesce(max(fi.sequence), 0) FROM record_events fi
          WHERE fi.aggregate_type = 'user_input' AND fi.aggregate_id = i.id AND fi.type = 'user_input.stopped') > max({SAID}, {since}))"
    )
}

/// Whether it is for an agent to start on: the person's word, from their window or a paired device, or what a coordinator was
/// told that starts one (`Message::wakes`), as their answer to its question.
pub const STARTS: &str = "((i.sender_kind IN ('window', 'paired_device') AND i.author_actor_id IN (SELECT pa.id FROM actors pa WHERE pa.kind = 'person'))
    OR EXISTS (SELECT 1 FROM record_events fi WHERE fi.aggregate_type = 'user_input' AND fi.aggregate_id = i.id
      AND fi.type IN ('user_input.accepted', 'user_input.interrupt_requested') AND json_extract(fi.payload, '$.wakes') = 1))";

/// Whether a turn went out with it that may have given it to its agent: it is never sent again by itself. Not where the agent
/// refused it, or had lost its session, nor where the person had it put back in line since.
#[must_use]
pub fn given() -> String {
    format!(
        "EXISTS (SELECT 1 FROM turn_delivery_inputs gi JOIN turn_deliveries gd ON gd.id = gi.delivery_id
          WHERE gi.user_input_id = i.id AND gd.delivered_at IS NOT NULL
            AND coalesce(gd.error_class, '') NOT IN ('turn_in_progress', 'session_lost')
            AND (SELECT coalesce(max(gf.sequence), 9223372036854775807) FROM record_events gf
              WHERE gf.aggregate_type = 'turn_delivery' AND gf.aggregate_id = gd.id) > {SAID})"
    )
}

/// Whether a message waits for a launch to start an agent on it: still in line, neither held, stopped, nor given to one
/// already.
pub fn waits_for_agent(connection: &Connection, input_id: &str) -> Result<bool, ReadError> {
    let waits = format!(
        "SELECT EXISTS (SELECT 1 FROM user_inputs i WHERE i.id = ?1 AND i.state = 'queued' AND i.held_for_person = 0
           AND NOT {} AND NOT {})",
        given(),
        stopped("0")
    );
    let waits = first(connection, &waits, [input_id], |row| row.get(0))?;
    Ok(waits.unwrap_or_default())
}

/// Keeps that a thread was stopped, on what waits in it: no launch starts an agent on that (`stopped`).
pub(crate) fn keep_stopped(
    writing: &Writing<'_>,
    thread_id: &str,
    system_id: &str,
) -> Result<(), ActError> {
    let waiting: Vec<(String, String)> = writing.read(|connection| {
        let waiting = "SELECT id, project_id FROM user_inputs WHERE thread_id = ?1 AND state = 'queued' AND held_for_person = 0";
        rows(connection, waiting, [thread_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .map_err(ActError::from)
    })?;
    for (id, project_id) in waiting {
        let revision = writing.change(&id, &set!("user_inputs"; "held_for_person" => 0))?;
        writing.record(&Fact {
            project_id: Some(&project_id),
            aggregate_type: AggregateType::UserInput,
            aggregate_id: &id,
            revision,
            kind: "user_input.stopped",
            payload: fields! {},
            actor_id: system_id,
            command_id: None,
        })?;
    }
    Ok(())
}
