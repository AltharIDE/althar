//! The wire as the store reads it: the shapes of `GetCollections`, `WatchFrom` and the objects the feed sends, as the
//! contract has them (packages/contracts, `api.schema.json`), and the contract's rules of where an object belongs and
//! what a change touches (its `sync/collections.ts` and `sync/touches.ts`).
//!
//! These are the store's own minimal types, not `althar-contract`'s generated ones: the store reads a handful of fields
//! of each object and passes the rest on as the workspace sent it, so an object here is its JSON with those fields read
//! out (`KeptObject`). Each type names the contract's it stands for, so it can be switched for the generated one (or
//! made from it) once that crate settles.

mod collections;
mod feed;
mod objects;
mod reads;
mod refusals;
mod shapes;

pub use collections::{
    CollectionKey, CollectionPlace, Membership, PlaceTerm, collections_of, collections_touched,
    compare_places, member_kind, place_in,
};
pub use feed::{
    Changed, ConnectionInfo, FeedPosition, FeedPositions, HeardEvent, OBJECT_KINDS, ObjectsWanted,
    Restart, SNAPSHOT_REASONS,
};
pub use objects::{FeedObject, GoneObject, KeptObject, ObjectKind, object_key};
pub use reads::{
    COLLECTION_PAGE, COLLECTIONS_AT_ONCE, CollectionAsk, CollectionRead, CollectionsRead, RESTARTS,
    Since,
};
pub use refusals::{Failure, Refusal};

use std::cmp::Ordering;

/// Two strings in JavaScript's order (`a < b`): by their UTF-16 code units, as the TypeScript store compares them.
pub fn text_order(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a.cmp(b);
    }
    a.encode_utf16().cmp(b.encode_utf16())
}
