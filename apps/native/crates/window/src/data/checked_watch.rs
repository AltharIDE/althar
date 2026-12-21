//! Where a read says each of the workspace's logs stood, checked as the window opens (the renderer's
//! `data/checkedWatch.ts`): this workspace's, each a place a log can have. A workspace that isn't the one asked for, or
//! places that can't be a log's, are refused as the runtime refuses them.

use althar_contract::{ApiError, FeedPosition, FeedPositions};
use althar_words::words;
use serde_json::Value;

/// `^[a-z]+_[0-9a-f]{32}$`, which a log and a workspace are named by (`FeedLog`).
fn is_log(text: &str) -> bool {
    text.split_once('_').is_some_and(|(prefix, id)| {
        !prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_lowercase()) && is_checkpoint(id)
    })
}

/// `^[0-9a-f]{32}$`, which a change's checkpoint is (`FeedCheckpoint`).
fn is_checkpoint(text: &str) -> bool {
    text.len() == 32
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether a place can be one of a log's: none before its first change, and a change's checkpoint at every other.
fn placed(position: &FeedPosition) -> bool {
    (position.sequence == 0) == position.checkpoint.is_none()
}

/// Why places a read says aren't the window's to watch from: another workspace's, or one that can't be a log's.
fn refusal(positions: &FeedPositions, workspace_id: &str) -> Option<Box<ApiError>> {
    if positions.workspace_id != workspace_id {
        Some(ApiError::new(
            "HomeMismatch",
            words().app.shared.checked_watch.another_workspace,
        ))
    } else if positions.logs.iter().all(placed) {
        None
    } else {
        Some(snapshot_required())
    }
}

fn snapshot_required() -> Box<ApiError> {
    ApiError::new(
        "SnapshotRequired",
        words().app.shared.checked_watch.history_changed,
    )
}

/// Where a read says each of the workspace's logs stood, checked: this workspace's, each a place a log can have.
pub fn checked_positions(
    value: &Value,
    workspace_id: &str,
) -> Result<FeedPositions, Box<ApiError>> {
    let positions: FeedPositions = serde_json::from_value(value.clone())
        .map_err(|error| ApiError::request_failed(error.to_string()))?;
    let wellformed = is_log(&positions.workspace_id)
        && positions.logs.iter().all(|position| {
            is_log(&position.log) && position.checkpoint.as_deref().is_none_or(is_checkpoint)
        });
    if !wellformed {
        return Err(ApiError::request_failed("places of a malformed shape"));
    }
    match refusal(&positions, workspace_id) {
        Some(refused) => Err(refused),
        None => Ok(positions),
    }
}
