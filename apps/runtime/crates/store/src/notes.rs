//! A project's notes (packages/runtime/src/store/threads/notes.ts; ADR-031): short decisions the person made that the code
//! doesn't show, kept across sessions. The person says one again in their own words, and drops what no longer holds: its
//! row is kept, so what it said stays on the record.

use althar_domain::AggregateType;
use althar_kit::errors::{ErrorCode, NoteRefusedWhy};
use althar_kit::js;
use althar_record::json::Json;
use althar_record::{Envelope, Fact, Writing, fields, set};

use crate::acts::ActError;
use crate::reads::first;

/// The most a note may say (`NOTE_LENGTH`), as JavaScript counts it.
const MOST: usize = 300;

/// A note's words as they are kept: on one line, each run of white space one space.
fn on_a_line(body: &str) -> String {
    let words = body.split(js::is_space).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// A note of the project's as it stands: its words, and when it was dropped.
type Standing = (String, Option<String>);

fn standing(
    writing: &Writing<'_>,
    project_id: &str,
    note_id: &str,
) -> Result<Option<Standing>, ActError> {
    writing.read(|connection| {
        Ok(first(
            connection,
            "SELECT body, dropped_at FROM project_notes WHERE id = ?1 AND project_id = ?2",
            (note_id, project_id),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?)
    })
}

/// Says one of a project's notes in the person's words, within what keeping one allows: the same words change nothing, and
/// one dropped, or not there, can't be changed.
pub fn edit(
    writing: &Writing<'_>,
    envelope: &Envelope,
    project_id: &str,
    note_id: &str,
    body: &str,
) -> Result<(), ActError> {
    let body = on_a_line(body);
    let refused = |why, most: Option<usize>| ErrorCode::NoteRefused {
        why,
        most: most.map(|most| most as i64),
    };
    if body.is_empty() {
        return Err(refused(NoteRefusedWhy::Empty, None).into());
    }
    if js::length(&body) > MOST {
        return Err(refused(NoteRefusedWhy::Long, Some(MOST)).into());
    }
    // The note's row, read in the transaction, says whether the project is there before any receipt names it.
    writing.once(envelope, Some(project_id), || {
        let Some((before, None)) = standing(writing, project_id, note_id)? else {
            return Err(ActError::not_found("note", note_id));
        };
        if before == body {
            return Ok(());
        }
        let revision = writing.change(note_id, &set!("project_notes"; "body" => body.clone()))?;
        let payload = fields! { "body" => body };
        record(
            writing,
            envelope,
            project_id,
            note_id,
            revision,
            "project_note.edited",
            payload,
        )
    })
}

/// Drops one of a project's notes: it no longer holds. One dropped already stays dropped.
pub fn drop(
    writing: &Writing<'_>,
    envelope: &Envelope,
    project_id: &str,
    note_id: &str,
) -> Result<(), ActError> {
    match standing(writing, project_id, note_id)? {
        None => return Err(ActError::not_found("note", note_id)),
        Some((_, Some(_))) => return Ok(()),
        Some((_, None)) => {}
    }
    writing.once(envelope, Some(project_id), || {
        let columns = set!("project_notes";
            "dropped_at" => writing.timestamp()?,
            "dropped_by_actor_id" => envelope.actor_id.clone(),
        );
        let revision = writing.change(note_id, &columns)?;
        let nothing = Json::Fields(Vec::new());
        record(
            writing,
            envelope,
            project_id,
            note_id,
            revision,
            "project_note.dropped",
            nothing,
        )
    })
}

fn record(
    writing: &Writing<'_>,
    envelope: &Envelope,
    project_id: &str,
    note_id: &str,
    revision: i64,
    kind: &'static str,
    payload: Json,
) -> Result<(), ActError> {
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::ProjectNote,
        aggregate_id: note_id,
        revision,
        kind,
        payload,
        actor_id: &envelope.actor_id,
        command_id: Some(&envelope.command_id),
    })?;
    Ok(())
}
