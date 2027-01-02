//! The calls of a task that wait on the person, as its thread has them.

use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_wire::generated::{AttentionRequest, AttentionRequestReached, HeardAttentionRequest};
use rusqlite::Connection;

use crate::calls::{CallRow, call_of};

pub fn waiting(
    connection: &Connection,
    task_id: &str,
) -> Result<Vec<HeardAttentionRequest>, ReadError> {
    let found = rows(
        connection,
        "SELECT a.id, a.kind, a.payload, a.created_at, (SELECT agent_id FROM provider_sessions WHERE id = a.provider_session_id) AS asker_agent_id,
          (SELECT model FROM provider_sessions WHERE id = a.provider_session_id) AS asker_model
        FROM attention_requests a WHERE a.task_id = ?1 AND a.state = 'open' ORDER BY a.created_at",
        [task_id],
        |row| {
            Ok(CallRow {
                id: row.get(0)?,
                kind: row.get(1)?,
                payload: row.get(2)?,
                created_at: row.get(3)?,
                asker_agent_id: row.get(4)?,
                asker_model: row.get(5)?,
                ..CallRow::default()
            })
        },
    )?;
    Ok(found.iter().map(shown).collect())
}

fn shown(row: &CallRow) -> HeardAttentionRequest {
    let call = call_of(row);
    HeardAttentionRequest::AttentionRequest(AttentionRequest {
        id: row.id.clone(),
        kind: call.kind,
        title: call.title,
        reason: call.reason,
        command: call.command,
        label: call.label,
        held: call.held,
        irreversible: call.irreversible,
        reached: call.reached.map(|(device, at)| AttentionRequestReached {
            device,
            at,
            extra: Default::default(),
        }),
        set_aside: call.set_aside,
        stuck: call.stuck,
        checkout: call.checkout,
        question: call.question,
        always: call.always,
        created_at: row.created_at.clone(),
        extra: Default::default(),
    })
}
