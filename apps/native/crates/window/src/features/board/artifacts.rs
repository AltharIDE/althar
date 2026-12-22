//! An artifact's own chat on the board (ADR-104; the renderer's `canvases/ArtifactOnBoard.tsx`), while it is open: in
//! Running while its chat works, in Needs you while it asks the person something. Before anything is drawn, the board's
//! own card stands for it, said to be an artifact; once there is a version, a tile that is mostly the artifact, still. A
//! question with choices is answered on the tile: the card goes to Running at once, its chat on the answer, and comes back
//! with a line where the answer couldn't go. Pressed, it opens the artifact in its room, never its chat as a task.
//!
//! Not yet: a picture of its latest version, which the desktop's main process draws and the native app doesn't.

use althar_contract::{BoardCall, BoardTask, CanvasSummary, QuestionFieldType};
use althar_store::store::Shown;
use althar_words::words;
use serde_json::Value;
use std::sync::Arc;

/// Its canvas among the project's: the one its chat is about, or that its chat last published.
pub fn canvas_of<'a>(
    canvases: &'a [CanvasSummary],
    task_id: &str,
    chat: Option<&BoardTask>,
) -> Option<&'a CanvasSummary> {
    let about = chat
        .and_then(|chat| chat.artifact.as_ref())
        .and_then(|artifact| artifact.canvas_id.as_deref());
    canvases.iter().find(|one| {
        one.chat
            .as_ref()
            .is_some_and(|chat| chat.task_id == task_id)
            || about == Some(one.id.as_str())
            || (one.latest.by.role.as_str() == "chat"
                && one.latest.by.task_id.as_deref() == Some(task_id))
    })
}

/// The choices of a question its chat asks, where its first field is one: what the tile offers to answer it with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub field: String,
    pub text: String,
    /// Each option's value, and what it says.
    pub options: Vec<(String, String)>,
}

pub fn choices_of(call: &BoardCall) -> Option<Choices> {
    let field = call.question.as_ref()?.fields.first()?;
    if field.r#type != QuestionFieldType::Choice || field.multiple {
        return None;
    }
    Some(Choices {
        field: field.id.clone(),
        text: field.question.clone(),
        options: (field.options.iter())
            .map(|one| (one.value.clone(), one.label.clone()))
            .collect(),
    })
}

/// What an artifact's tile says: its title, where it stands, and its question.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub title: String,
    pub asks: bool,
    pub word: String,
    pub question: Option<Question>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// Answered in its chat, in the artifact's room.
    Words(String),
    Choices(Choices),
}

/// Its tile, with `failed` why its last answer couldn't go, said over its choices; none while nothing is drawn and it
/// asks nothing, when the board's own card stands for it.
pub fn tile_of(
    work: &BoardTask,
    canvas: Option<&CanvasSummary>,
    call: Option<&BoardCall>,
    failed: Option<&str>,
) -> Option<Tile> {
    let text = &words().app.projects.artifact_on_board;
    let latest = canvas.map(|canvas| &canvas.latest);
    if latest.is_none() && call.is_none() {
        return None;
    }
    Some(Tile {
        title: latest.map_or_else(|| work.title.clone(), |latest| latest.title.clone()),
        asks: call.is_some(),
        word: match (call, latest) {
            (Some(_), _) => text.asks.to_owned(),
            (None, None) => text.drawing.to_owned(),
            (None, Some(latest)) => text.drawing_next(latest.number.get() + 1.0),
        },
        question: call.map(|call| match choices_of(call) {
            None => Question::Words(
                call.question
                    .as_ref()
                    .and_then(|question| question.fields.first())
                    .map_or_else(|| call.title.clone(), |field| field.question.clone()),
            ),
            Some(mut choices) => {
                if let Some(failed) = failed {
                    choices.text = format!("{failed} {}", choices.text);
                }
                Question::Choices(choices)
            }
        }),
    })
}

/// Its card with a call answered: its chat at work on it, in Running.
pub fn answered_of(card: &Shown, call_id: &str) -> Option<Shown> {
    if !card.has_task() {
        return Some(card.clone());
    }
    card.with(|json| {
        if let Some(Value::Object(task)) = json.get_mut("task") {
            task.insert("phase".into(), Value::String("running".into()));
        }
        if let Some(Value::Array(calls)) = json.get_mut("calls") {
            calls.retain(|one| one.get("id").and_then(Value::as_str) != Some(call_id));
        }
    })
    .ok()
    .map(Arc::new)
}
