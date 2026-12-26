//! Collections as a client holds them (docs/plans/sync.md, "Collections: lists that know what they hold"): a parent and
//! its members of one kind, in an order, each knowing which part of itself it holds and as of where. A part held
//! reaches the newest, from a place, or is all of it; the feed sends every change of a scope, so a part that reaches the
//! newest stays whole as members arrive, and each older page read takes it further back. What a member is, and where it
//! goes, is its object's (`collections_of`): a collection only says how much of itself it holds.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

use crate::wire::{CollectionKey, CollectionPlace, compare_places, text_order};

/// Where the part of a collection held begins: none of it read yet (or what was read let go), all of it, or every member
/// from a place to the newest. A place is shared, not copied, so a screen can tell the part it drew from one read again.
#[derive(Clone, Debug)]
pub enum Start {
    Unread,
    Whole,
    At(Arc<CollectionPlace>),
}

impl Start {
    /// From what a read says: from a place, or all of it.
    pub fn read(from: Option<Arc<CollectionPlace>>) -> Start {
        from.map_or(Start::Whole, Start::At)
    }

    pub fn is_read(&self) -> bool {
        !matches!(self, Start::Unread)
    }

    /// The same start, as a screen tells one from another: the same place, not one alike.
    pub fn same(&self, other: &Start) -> bool {
        match (self, other) {
            (Start::Unread, Start::Unread) | (Start::Whole, Start::Whole) => true,
            (Start::At(a), Start::At(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// Where it begins, for the wire: the place, none for all of it; nothing for none read.
    pub fn place(&self) -> Option<Option<&CollectionPlace>> {
        match self {
            Start::Unread => None,
            Start::Whole => Some(None),
            Start::At(place) => Some(Some(place)),
        }
    }
}

/// A collection the store holds, or has held and keeps.
#[derive(Clone, Debug)]
pub struct Held {
    pub key: CollectionKey,
    pub name: String,
    /// Where the part held begins.
    pub from: Start,
    /// Its version as read, for a collection its record rewrites: a part read at another is let go.
    pub version: Option<i64>,
    /// The log whose changes move it, as read: a fresh read of that log lets it go.
    pub log: Option<String>,
    /// Where the workspace's order stood when it was last current: a change it missed after this leaves it out of date.
    pub as_of: i64,
    /// The first change it missed, since it was last current: where it catches up from. None while current.
    pub stale_from: Option<i64>,
    /// Its log can't be gone on with (`SnapshotRequired`): it shows what it held until its newest part is read again,
    /// by a read asked after then (the store's mark), which then takes the place of what it held. None while it goes on.
    pub truncated: Option<i64>,
    /// The newest read of its newest part, or of what moved in it, that landed, by the store's mark as it was asked.
    pub read_after: i64,
    /// The newest read that moved it on but landed behind where the store stood, by its mark: it is out of date from a
    /// change the read came before, which a read asked now sees. 0 for none.
    pub behind_after: i64,
    /// A press that waited out its time waits for it to be read by a read asked after this mark; -1 for none.
    pub check_after: i64,
    /// Its last read failed, or answered what this client can't use, or left it needing what it asked.
    pub failed: bool,
    /// The workspace has no such thread or project.
    pub missing: bool,
    /// How many screens hold it now.
    pub holders: u32,
    /// When it was last let go by a screen, by the store's count of those let go.
    pub used_at: u64,
}

impl Held {
    pub fn new(key: CollectionKey) -> Held {
        Held {
            name: key.name(),
            key,
            from: Start::Unread,
            version: None,
            log: None,
            as_of: 0,
            stale_from: None,
            truncated: None,
            read_after: 0,
            behind_after: 0,
            check_after: -1,
            failed: false,
            missing: false,
            holders: 0,
            used_at: 0,
        }
    }
}

/// Of two places a part begins at, the one further back: all of it, before any.
pub fn further_back(a: Start, b: Start) -> Start {
    match (a, b) {
        (Start::At(a), Start::At(b)) => {
            if compare_places(&a, &b) != Ordering::Greater {
                Start::At(a)
            } else {
                Start::At(b)
            }
        }
        _ => Start::Whole,
    }
}

/// A member's place in its collection, and the key of its object.
#[derive(Clone, Debug)]
pub struct Placed {
    pub place: CollectionPlace,
    pub key: String,
}

fn compare(a: &Placed, b: &Placed) -> Ordering {
    compare_places(&a.place, &b.place).then_with(|| text_order(&a.key, &b.key))
}

/// Where one goes in a list kept in order: the first not before it.
fn lower_bound(list: &[Placed], one: &Placed) -> usize {
    list.partition_point(|placed| compare(placed, one) == Ordering::Less)
}

/// Every collection's members as placed, in order, whatever part of each is held.
#[derive(Default)]
pub struct Placement {
    lists: HashMap<String, Vec<Placed>>,
}

impl Placement {
    pub fn add(&mut self, name: &str, one: Placed) {
        let list = self.lists.entry(name.to_owned()).or_default();
        let at = lower_bound(list, &one);
        list.insert(at, one);
    }

    pub fn remove(&mut self, name: &str, one: &Placed) {
        let Some(list) = self.lists.get_mut(name) else {
            return;
        };
        let at = lower_bound(list, one);
        if list.get(at).is_some_and(|placed| placed.key == one.key) {
            list.remove(at);
        }
    }

    /// The members placed from a start on, in order: all of them for the whole.
    pub fn from(&self, name: &str, from: &Start) -> &[Placed] {
        let Some(list) = self.lists.get(name) else {
            return &[];
        };
        match from {
            Start::Unread => &[],
            Start::Whole => list,
            Start::At(place) => {
                &list[lower_bound(
                    list,
                    &Placed {
                        place: (**place).clone(),
                        key: String::new(),
                    },
                )..]
            }
        }
    }
}
