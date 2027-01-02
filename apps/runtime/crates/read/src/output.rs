//! What a command in a thread printed, as kept when it ended (`outputText`, packages/runtime/src/sessions/reading.ts). One
//! still running is read from what its session has printed so far: there are none yet, so each is read as kept.

use althar_rt_store::reads::first;
use althar_rt_store::{Artifacts, ReadError};
use althar_wire::generated::OutputText;
use rusqlite::Connection;
use rusqlite::types::Value;

/// An output kept: by its digest, and how many bytes were dropped from its middle.
pub struct Output {
    item_id: String,
    sha256: String,
    dropped: f64,
}

/// The output an item of the thread keeps.
pub fn output(
    connection: &Connection,
    thread_id: &str,
    item_id: &str,
) -> Result<Output, ReadError> {
    let found = first(
        connection,
        "SELECT json_extract(content, '$.output.sha256') AS sha256, json_extract(content, '$.output.dropped') AS dropped
      FROM thread_items WHERE id = ?1 AND thread_id = ?2 AND kind = 'tool_call'",
        [item_id, thread_id],
        |row| Ok((row.get::<_, Value>(0)?, row.get::<_, Option<f64>>(1)?)),
    )?;
    match found {
        Some((Value::Text(sha256), dropped)) => Ok(Output {
            item_id: item_id.to_owned(),
            sha256,
            dropped: dropped.unwrap_or(0.0),
        }),
        _ => Err(ReadError::not_found("output", item_id)),
    }
}

/// Its text.
pub fn text(output: Output, artifacts: &Artifacts) -> Result<OutputText, ReadError> {
    let text = artifacts
        .text(&output.sha256)
        .ok_or_else(|| ReadError::not_found("output", output.item_id))?;
    Ok(OutputText {
        text,
        dropped: output.dropped.into(),
        extra: Default::default(),
    })
}
