//! What a screen reads of the store, at one moment (`Store::snapshot`): every object as shown, with what each press held
//! shows of it, and every collection held, each knowing how much of itself it holds. A snapshot never changes; the next
//! is another, which keeps every part that didn't change (the same `Arc`), so a screen that reads a part again finds the
//! same one and draws nothing anew.

use std::sync::Arc;

use indexmap::IndexMap;

use super::collections::Start;
use crate::wire::{CollectionKey, KeptObject};

/// An object as a screen shows it: shared, so a screen can tell the one it drew from another (`Arc::ptr_eq`).
pub type Shown = Arc<KeptObject>;

/// A collection as a screen reads it.
#[derive(Clone, Debug)]
pub struct CollectionView {
    pub key: CollectionKey,
    /// The members held, in its order: from where the part held begins to the newest.
    pub members: Vec<Shown>,
    /// Where the part held begins, for its next older page.
    pub from: Start,
    /// Some of it is read: one not yet read is drawn as its outline, never as empty.
    pub read: bool,
    /// All of it is held: only then is an empty one empty.
    pub whole: bool,
    /// Changed since it was last current, and not yet caught up: it shows what it held meanwhile.
    pub stale: bool,
    /// Its last read failed, or answered what this client can't use: it is asked again in a moment, and shows what it
    /// held meanwhile, or its outline, never as empty.
    pub failed: bool,
    /// The workspace has no such thread or project.
    pub missing: bool,
    /// Its version as read, for a collection its record rewrites.
    pub version: Option<i64>,
}

impl CollectionView {
    /// Two views alike, which a screen then keeps the first of: the same members, by object, and the same standing.
    pub fn alike(&self, other: &CollectionView) -> bool {
        self.from.same(&other.from)
            && self.read == other.read
            && self.whole == other.whole
            && self.stale == other.stale
            && self.failed == other.failed
            && self.missing == other.missing
            && self.version == other.version
            && self.members.len() == other.members.len()
            && self
                .members
                .iter()
                .zip(&other.members)
                .all(|(a, b)| Arc::ptr_eq(a, b))
    }
}

/// Objects shown, by id, in the order they were first shown.
pub type ShownById = IndexMap<String, Shown>;

/// The store at one moment.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// Every task's card shown, and each project's own, by id.
    pub cards: Arc<ShownById>,
    /// Every project listed, by id.
    pub projects: Arc<ShownById>,
    /// Each thread's items shown, by thread, then id.
    pub items: Arc<IndexMap<String, Arc<ShownById>>>,
    /// Every collection held, or kept, by its name.
    pub collections: Arc<IndexMap<String, Arc<CollectionView>>>,
    /// The presses held, by their command's id, in the order they were pressed.
    pub presses: Arc<Vec<String>>,
}
