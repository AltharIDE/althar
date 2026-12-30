//! The project's notes, as an agent keeps and drops them (`keep` and `drop`, packages/runtime/src/coordinator/
//! coordinator.ts; ADR-031).

use althar_kit::errors::{ErrorCode, NoteRefusedWhy};
use althar_kit::js::{length, trim};
use althar_record::fields;
use althar_rt_store::notes::{self, NOTE_LENGTH, NOTES_KEPT};
use althar_rt_store::{ActError, ReadError};
use althar_rules::json::Json;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::Parts;

/// The one field each takes.
fn given(call: &Call, key: &str) -> String {
    let field = call.input.as_ref().and_then(|input| input.field(key));
    field.and_then(Json::text).unwrap_or_default().to_owned()
}

/// Why a note isn't kept, for the agent to say it otherwise.
fn refused(note: &str, why: NoteRefusedWhy) -> Option<String> {
    Some(match why {
        NoteRefusedWhy::Empty => "Say what the person decided, in a sentence.".to_owned(),
        NoteRefusedWhy::Long => format!(
            "That note is {} characters. Keep it to {NOTE_LENGTH}: the decision, in a sentence or two.",
            length(trim(note))
        ),
        NoteRefusedWhy::Full => format!(
            "The project keeps {NOTES_KEPT} notes at most. Drop one that no longer holds with drop_note first; list_notes lists them."
        ),
        _ => return None,
    })
}

/// `keep_note`: a decision the person made. The same words as one kept now are that note.
pub(super) async fn keep(parts: Parts, call: Call) -> Result<Answer, Failure> {
    let note = given(&call, "note");
    let (here, body) = (parts.clone(), note.clone());
    let project_id = call.access.project_id;
    let kept = parts.ledger.write(None, move |writing| {
        let payload = fields! { "note" => body.clone() };
        let envelope = here.envelope(writing, "project.note.keep", payload)?;
        notes::keep(writing, &envelope, &project_id, &body)
    });
    let kept = kept.await.map_err(|error| {
        let why = match &error {
            ActError::Refused(code) => match **code {
                ErrorCode::NoteRefused { why, .. } => refused(&note, why),
                _ => None,
            },
            _ => None,
        };
        why.map_or_else(|| parts.says.failed(error), Failure::Refused)
    })?;
    let id = kept.note_id;
    Ok(Answer::Text(if kept.kept {
        format!("Kept as {id}.")
    } else {
        format!("The project has that note already, as {id}.")
    }))
}

/// `drop_note`: one that no longer holds. Dropped already, it stays dropped.
pub(super) async fn drop(parts: Parts, call: Call) -> Result<Answer, Failure> {
    let id = given(&call, "id");
    let (here, note_id) = (parts.clone(), id.clone());
    let project_id = call.access.project_id;
    let dropped = parts.ledger.write(None, move |writing| {
        let payload = fields! { "noteId" => note_id.clone() };
        let envelope = here.envelope(writing, "project.note.drop", payload)?;
        notes::drop(writing, &envelope, &project_id, &note_id)
    });
    dropped.await.map_err(|error| match error {
        ActError::Read(ReadError::NotFound { .. }) => Failure::Refused(format!(
            "The project has no note {id}. list_notes lists them, by their ids."
        )),
        error => parts.says.failed(error),
    })?;
    Ok(Answer::Text(format!("Dropped {id}.")))
}
