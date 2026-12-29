//! The person's comments on a project's canvases (packages/runtime/src/store/threads/canvasComments.ts; ADR-104), kept with
//! the message that sends them, in its command: what the canvas's agents read with `canvas_read`, and the window beside the
//! canvas.

use althar_domain::{AggregateType, kinds};
use althar_kit::js;
use althar_record::json::Json;
use althar_record::{Change, Writing, set};

use crate::acts::ActError;
use crate::reads::first;

/// The most a comment says (`CANVAS_LIMITS.note`).
const NOTE: usize = 2_000;

/// A comment as the person's message sends it: on a version of a canvas, at a place in it.
#[derive(Clone, Debug, PartialEq)]
pub struct SentComment {
    pub canvas_id: String,
    pub version: i64,
    /// Where it stands, as the window names it.
    pub anchor: Json,
    pub body: String,
}

/// The message that sends comments.
#[derive(Clone, Copy, Debug)]
pub struct Sending<'a> {
    pub project_id: &'a str,
    pub thread_id: &'a str,
    pub input_id: &'a str,
    pub actor_id: &'a str,
}

/// Keeps the person's comments on canvases with the message that sends them, inside its command's transaction: each on a
/// canvas of the message's own project, at a version it has. One that isn't refuses the message whole.
pub fn keep_comments(
    writing: &Writing<'_>,
    sending: Sending<'_>,
    comments: &[SentComment],
) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    let mut touched: Vec<&str> = Vec::new();
    for (position, comment) in (1_i64..).zip(comments) {
        let there: Option<i64> = writing.read(|connection| {
            first(
                connection,
                "SELECT 1 FROM canvases c JOIN canvas_versions v ON v.canvas_id = c.id
        WHERE c.id = ?1 AND c.project_id = ?2 AND v.number = ?3",
                (&comment.canvas_id, sending.project_id, comment.version),
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        if there.is_none() {
            let id = format!("{}:{}", comment.canvas_id, comment.version);
            return Err(ActError::not_found("canvas_version", id));
        }
        writing.insert(&set!("canvas_comments";
            "id" => writing.id::<kinds::CanvasComment>()?,
            "canvas_id" => comment.canvas_id.clone(),
            "version" => comment.version,
            "anchor" => comment.anchor.text(),
            "body" => js::slice_to(&comment.body, NOTE),
            "author_actor_id" => sending.actor_id.to_owned(),
            "user_input_id" => sending.input_id.to_owned(),
            "thread_id" => sending.thread_id.to_owned(),
            "position" => position,
            "created_at" => at.clone(),
        ))?;
        if !touched.contains(&comment.canvas_id.as_str()) {
            touched.push(&comment.canvas_id);
        }
    }
    for canvas_id in touched {
        writing.notify(&Change {
            project_id: Some(sending.project_id),
            aggregate_type: AggregateType::Canvas,
            aggregate_id: canvas_id,
            revision: 1,
        })?;
    }
    Ok(())
}
