//! Collections read in one call (`GetCollections`): what a client asks of each (`CollectionAsk`), and what the workspace
//! answers, every collection at one place in its order (`CollectionsRead`).

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::collections::{CollectionKey, CollectionPlace};
use super::feed::FeedPositions;
use super::objects::{FeedObject, feed_objects};
use super::shapes::open_literal;

/// The most collections one call reads (`COLLECTIONS_AT_ONCE`).
pub const COLLECTIONS_AT_ONCE: usize = 32;

/// How many members of a paged collection a call reads at most, and where a client doesn't say (`COLLECTION_PAGE`).
pub struct CollectionPage {
    pub most: usize,
    pub unsaid: usize,
}

pub const COLLECTION_PAGE: CollectionPage = CollectionPage {
    most: 200,
    unsaid: 50,
};

/// Where a collection was current to, and the version it held (`CollectionSince`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Since {
    pub cursor: i64,
    pub version: Option<i64>,
}

/// One collection, and the part of it wanted (`CollectionAsk`): its newest members; a page older than one it holds
/// (`before`); or what moved in it since a place (`since`). One of the three, never two.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CollectionAsk {
    pub key: CollectionKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<CollectionPlace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Since>,
}

impl CollectionAsk {
    /// Its newest part, as many as the workspace reads where none is said.
    pub fn newest(key: CollectionKey) -> CollectionAsk {
        CollectionAsk {
            key,
            limit: None,
            before: None,
            since: None,
        }
    }
}

/// Why a collection asked for what moved since a place was read again from its newest (`RESTARTS`): a newer
/// workspace's other reason reads as `unknown`.
pub const RESTARTS: [&str; 5] = ["far", "version", "unfilled", "ahead", "whole"];

/// A collection as read (`CollectionRead`): a part of it, what moved in it, none to read, or a newer workspace's answer.
#[derive(Clone, Debug)]
pub enum CollectionRead {
    /// A part, from a place to the newest, or the members read older than the one asked (`CollectionRange`).
    Range {
        members: Vec<FeedObject>,
        /// Where the part read begins; none where it reaches the start.
        from: Option<CollectionPlace>,
        version: Option<i64>,
        log: Option<String>,
        /// Read from its newest in place of what moved since, where that was asked: why.
        restarted: Option<String>,
    },
    /// What moved in it since the place asked, each member as it is now (`CollectionChanges`).
    Changes {
        members: Vec<FeedObject>,
        version: Option<i64>,
        log: Option<String>,
    },
    /// The workspace has no such thread or project (`CollectionNotFound`).
    NotFound,
    /// An answer this client doesn't know: read it again.
    Unknown,
}

#[derive(Deserialize)]
struct RangeWire {
    #[serde(deserialize_with = "feed_objects")]
    members: Vec<FeedObject>,
    from: Option<CollectionPlace>,
    version: Option<i64>,
    log: Option<String>,
    #[serde(default)]
    restarted: Option<String>,
}

#[derive(Deserialize)]
struct ChangesWire {
    #[serde(deserialize_with = "feed_objects")]
    members: Vec<FeedObject>,
    version: Option<i64>,
    log: Option<String>,
}

impl<'de> Deserialize<'de> for CollectionRead {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<CollectionRead, D::Error> {
        let value = Value::deserialize(deserializer)?;
        match value.get("_tag").and_then(Value::as_str) {
            Some("Range") => {
                let range: RangeWire = serde_json::from_value(value).map_err(D::Error::custom)?;
                Ok(CollectionRead::Range {
                    members: range.members,
                    from: range.from,
                    version: range.version,
                    log: range.log,
                    restarted: range
                        .restarted
                        .map(|why| open_literal(why, &RESTARTS, "unknown")),
                })
            }
            Some("Changes") => {
                let changes: ChangesWire =
                    serde_json::from_value(value).map_err(D::Error::custom)?;
                Ok(CollectionRead::Changes {
                    members: changes.members,
                    version: changes.version,
                    log: changes.log,
                })
            }
            Some("NotFound") => Ok(CollectionRead::NotFound),
            _ => Ok(CollectionRead::Unknown),
        }
    }
}

/// Every collection asked, in the order asked, read at one place in the workspace's order (`CollectionsRead`).
#[derive(Clone, Debug, Deserialize)]
pub struct CollectionsRead {
    /// Where the workspace's order stood as they were read.
    pub cursor: i64,
    /// Where each log stood.
    pub positions: FeedPositions,
    pub collections: Vec<CollectionRead>,
}
