//! The feed (`WatchFrom`) as the store reads it: what it asks for (`ObjectsWanted`), from where (`FeedPositions`), and
//! what it hears (`HeardEvent`): a change, with the objects it moved where the workspace could tell them, or a log the
//! workspace can't go on with from where the client stood. Every other event the feed sends passes the store by.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::objects::{FeedObject, some_feed_objects};
use super::shapes::open_literal;

/// The kinds of object a workspace makes (`OBJECT_KINDS`).
pub const OBJECT_KINDS: [&str; 3] = ["card", "item", "project"];

/// Where a client stands in one log (`FeedPosition`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedPosition {
    pub log: String,
    pub sequence: i64,
    pub checkpoint: Option<String>,
}

/// Where a client stands in each of a workspace's logs (`FeedPositions`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedPositions {
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    pub logs: Vec<FeedPosition>,
}

/// What a watch asks to be sent with each change (`ObjectsWanted`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectsWanted {
    pub kinds: Vec<String>,
    /// The threads whose items it wants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threads: Option<Vec<String>>,
}

/// A change on a log (`HeardEvent`'s `Changed`).
#[derive(Clone, Debug, Deserialize)]
pub struct Changed {
    pub cursor: i64,
    pub log: String,
    pub sequence: i64,
    pub checkpoint: String,
    #[serde(rename = "aggregateType")]
    pub aggregate_type: String,
    #[serde(rename = "aggregateId")]
    pub aggregate_id: String,
    #[serde(rename = "projectId")]
    pub project_id: Option<String>,
    #[serde(rename = "threadId")]
    pub thread_id: Option<String>,
    /// What it moved, where the workspace could tell; none where it couldn't.
    #[serde(default, deserialize_with = "some_feed_objects")]
    pub objects: Option<Vec<FeedObject>>,
    /// The command that caused it, named to the client that sent it.
    #[serde(default)]
    pub command: Option<String>,
    /// What a task was renamed to by this change, and whether an agent did it (the feed's `renamedTo`, `renamedByAgent`).
    #[serde(rename = "renamedTo", default)]
    pub renamed_to: Option<String>,
    #[serde(rename = "renamedByAgent", default)]
    pub renamed_by_agent: Option<bool>,
}

/// Why a log can't go on from where the client stood (`SNAPSHOT_REASONS`): a newer workspace's other reason reads as
/// `unknown`.
pub const SNAPSHOT_REASONS: [&str; 5] = ["moved", "elsewhere", "mismatch", "too_old", "unheld"];

/// A log the workspace can't go on with from where the client stood (`HeardEvent`'s `SnapshotRequired`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Restart {
    pub log: String,
    /// Why: one of `SNAPSHOT_REASONS`, or `unknown` for one a newer workspace says.
    #[serde(deserialize_with = "snapshot_reason")]
    pub why: String,
    pub position: Option<FeedPosition>,
}

fn snapshot_reason<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    String::deserialize(deserializer).map(|why| open_literal(why, &SNAPSHOT_REASONS, "unknown"))
}

/// What the feed says, as the store reads it.
#[derive(Clone, Debug)]
pub enum HeardEvent {
    Changed(Changed),
    SnapshotRequired(Restart),
    /// Any other event: what streams, presence, a newer workspace's own. The store passes it by.
    Other,
}

impl<'de> Deserialize<'de> for HeardEvent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<HeardEvent, D::Error> {
        let value = Value::deserialize(deserializer)?;
        match value.get("_tag").and_then(Value::as_str) {
            Some("Changed") => serde_json::from_value(value)
                .map(HeardEvent::Changed)
                .map_err(D::Error::custom),
            Some("SnapshotRequired") => serde_json::from_value(value)
                .map(HeardEvent::SnapshotRequired)
                .map_err(D::Error::custom),
            _ => Ok(HeardEvent::Other),
        }
    }
}

/// What the workspace says of a connection (`ConnectionInfo`), as the store reads it: the number it works each kind
/// of object out by, which none says before objects. The rest passes the store by.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct ConnectionInfo {
    #[serde(default)]
    pub projections: Option<std::collections::BTreeMap<String, i64>>,
}
