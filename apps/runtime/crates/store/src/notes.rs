//! A project's notes (packages/runtime/src/store/threads/notes.ts; ADR-031): short decisions the person made that the code
//! doesn't show, such as "issue drafts need an approval card, on every tracker". The coordinator keeps them as the person
//! makes them, and every session of it starts with them, so a decision outlives the session it was made in. The person says
//! one again in their own words, and drops what no longer holds: its row is kept, so what it said stays on the record.

use althar_domain::{ActorKind, AggregateType, kinds};
use althar_kit::errors::{ErrorCode, NoteRefusedWhy};
use althar_kit::js;
use althar_record::json::Json;
use althar_record::{Envelope, Fact, Writing, fields, set};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::acts::ActError;
use crate::reads::{ReadError, first, rows};

/// The most a note may say, as JavaScript counts it.
pub const NOTE_LENGTH: usize = 300;

/// How many notes a project keeps at once, so every brief that holds them stays short.
pub const NOTES_KEPT: usize = 40;

/// One of a project's notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: String,
    pub body: String,
    pub created_at: String,
    /// The person kept it, rather than the coordinator.
    pub by_person: bool,
}

/// The project's notes, oldest first.
pub fn notes_of(connection: &Connection, project_id: &str) -> Result<Vec<Note>, ReadError> {
    rows(
        connection,
        "SELECT n.id, n.body, n.created_at, a.kind FROM project_notes n JOIN actors a ON a.id = n.created_by_actor_id
      WHERE n.project_id = ?1 AND n.dropped_at IS NULL ORDER BY n.created_at, n.rowid",
        [project_id],
        |row| {
            let kind: String = row.get(3)?;
            Ok(Note {
                id: row.get(0)?,
                body: row.get(1)?,
                created_at: row.get(2)?,
                by_person: kind == ActorKind::Person.as_str(),
            })
        },
    )
}

/// The notes as a brief or a tool lists them, one a line, by their ids; empty with none.
pub fn say_notes(notes: &[Note]) -> String {
    let line = |note: &Note| format!("- {}: {}", note.id, note.body);
    notes.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// A note's words as they are kept: on one line, each run of white space one space. Refused where they say nothing, or
/// more than a sentence or two.
fn on_a_line(body: &str) -> Result<String, ActError> {
    let words = body.split(js::is_space).filter(|word| !word.is_empty());
    let line = words.collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return Err(refused(NoteRefusedWhy::Empty, None));
    }
    if js::length(&line) > NOTE_LENGTH {
        return Err(refused(NoteRefusedWhy::Long, Some(NOTE_LENGTH)));
    }
    Ok(line)
}

/// A note that can't be kept, with the limit it is over: a note's characters, or the notes a project keeps.
fn refused(why: NoteRefusedWhy, most: Option<usize>) -> ActError {
    let most = most.map(|most| most as i64);
    ErrorCode::NoteRefused { why, most }.into()
}

/// Keeps a note in the project, or finds the same words kept already: its id, and whether it is new.
pub fn keep(
    writing: &Writing<'_>,
    envelope: &Envelope,
    project_id: &str,
    body: &str,
) -> Result<Kept, ActError> {
    let body = on_a_line(body)?;
    writing.once(envelope, Some(project_id), || {
        let kept: Vec<(String, String)> = writing.read(|connection| {
            rows(
                connection,
                "SELECT id, body FROM project_notes WHERE project_id = ?1 AND dropped_at IS NULL",
                [project_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(ActError::from)
        })?;
        // The same decision, kept twice, is one note.
        let same = |known: &&(String, String)| known.1.to_lowercase() == body.to_lowercase();
        if let Some((note_id, _)) = kept.iter().find(same) {
            let note_id = note_id.clone();
            return Ok(Kept {
                note_id,
                kept: false,
            });
        }
        if kept.len() >= NOTES_KEPT {
            return Err(refused(NoteRefusedWhy::Full, Some(NOTES_KEPT)));
        }
        let note_id = writing.id::<kinds::ProjectNote>()?;
        writing.insert(&set!("project_notes";
            "id" => note_id.clone(),
            "project_id" => project_id.to_owned(),
            "body" => body.clone(),
            "created_by_actor_id" => envelope.actor_id.clone(),
            "created_at" => writing.timestamp()?,
        ))?;
        let payload = fields! { "body" => body };
        let kind = "project_note.kept";
        record(writing, envelope, project_id, &note_id, 1, kind, payload)?;
        Ok(Kept {
            note_id,
            kept: true,
        })
    })
}

/// A note as keeping it left it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    pub note_id: String,
    /// It is new, rather than one of the same words.
    pub kept: bool,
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
    let body = on_a_line(body)?;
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
