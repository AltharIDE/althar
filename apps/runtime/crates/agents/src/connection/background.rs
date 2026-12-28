//! What an agent leaves running: a command it sent to the background, such as a dev server or a watcher. Claude Code's
//! and Codex's adapters report these to a client that asks, through the JetBrains AIR `asyncTasks` extension: one is
//! spawned, its output goes somewhere, and it ends, by itself or because it was stopped. ACP's schema doesn't have these
//! updates, so the connection takes them off the stream before it is read by it.
//!
//! Only commands. Claude Code reports some of its other background work the same way, which isn't the person's to see or
//! stop here. A command's name is what the agent calls it: Codex's is the command, Claude Code's is what the command's
//! tool call says it does; the tool call has the command.

use serde_json::Value;

use super::events::{BackgroundEnd, SessionEvent};
use crate::json::{Fields, fields, filled};

/// The AIR capability that asks for them.
pub(super) const ASYNC_TASKS: &str = "asyncTasks";

/// The request that stops one: it answers whether it was, as `stopped`.
pub(super) const STOP: &str = "_session/async_task/stop";

/// What a `session/update` says of a command left running, taken off the stream.
#[derive(Debug, PartialEq)]
pub enum Taken {
    /// The update is about something else.
    NotIt,
    /// It is one of these, but about no command, or says too little to be one.
    Unheard,
    /// What it says, of a session.
    Heard(String, Box<SessionEvent>),
}

/// Reads a `session/update`'s params for what they say of a command left running.
pub fn take_background(params: Option<&Value>) -> Taken {
    let update = fields(params).and_then(|params| fields(params.get("update")));
    let Some(update) = update.filter(|update| {
        filled(update.get("sessionUpdate")).is_some_and(|name| name.starts_with("async_task_"))
    }) else {
        return Taken::NotIt;
    };
    let session = params.and_then(|params| filled(params.get("sessionId")));
    match (session, event_of(update)) {
        (Some(session), Some(event)) => Taken::Heard(session.to_owned(), Box::new(event)),
        _ => Taken::Unheard,
    }
}

/// The background event in an update: none for background work that isn't a command.
fn event_of(update: &Fields) -> Option<SessionEvent> {
    let said = |key: &str| filled(update.get(key)).map(str::to_owned);
    let id = said("asyncTaskId")?;
    let output_path = said("outputFilePath");
    let output = |id: String, path: Option<String>| {
        Some(SessionEvent::BackgroundOutput {
            id,
            output_path: path?,
        })
    };
    match filled(update.get("sessionUpdate"))? {
        "async_task_spawned" => (update.get("taskType")?.as_str()? == "shell").then(|| {
            SessionEvent::BackgroundStarted {
                id,
                name: said("name")
                    .or_else(|| said("description"))
                    .unwrap_or_default(),
                tool_call_id: said("toolCallId"),
                output_path,
            }
        }),
        "async_task_progress" => output(id, output_path),
        "async_task_state_update" => {
            let end = match filled(update.get("state")) {
                Some("completed") => BackgroundEnd::Completed,
                Some("failed") => BackgroundEnd::Failed,
                Some("stopped") => BackgroundEnd::Stopped,
                // Running again or paused: still running, as far as the person can tell.
                _ => return output(id, output_path),
            };
            Some(SessionEvent::BackgroundEnded { id, end })
        }
        _ => None,
    }
}
