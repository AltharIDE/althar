//! The client's store (docs/plans/sync.md, "One store for every client"): the objects as the workspace said them, by
//! kind and id; the collections screens hold, each knowing how much of itself it holds and as of where; the presses
//! held; and where it stands in each of the workspace's logs. A screen reads it at one moment (`snapshot`) and hears when
//! it moves (`subscribe`).
//!
//! Everything the workspace says goes in whole, in one update: a batch of the feed (`heard`), with its objects, the
//! changes it couldn't send objects for marking what they touched out of date, a log the workspace can't go on with
//! truncating its collections, and each press whose cause arrived letting go in the same update; a read of collections
//! (`read`), each part read taking the place of what was held there. Nothing here waits or reads a clock: what drives it
//! (sync/driver.rs) says the time where it matters.
//!
//! TanStack DB keeps its collections the same way (its `CollectionStateManager`, MIT, Copyright (c) 2025 Kyle Mathews):
//! synced rows under the optimistic ones worked out from them, a sync transaction applied whole, a truncate that keeps
//! what is pressed and shows the rows read again in the update that brings them, and a settled press held while the
//! sync that confirms it is on its way, so both show together. The code here is this store's own, ported from the
//! TypeScript store (packages/client-store/src/store/store.ts) line for line, so the two behave the same; the vectors
//! in tests/vectors hold it to that.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};

use super::collections::{Held, Placed, Placement, Start, further_back};
use super::objects::{Moved, Parent, Synced};
use super::presses::{Edit, Holding, Made, Press, Said, Standing, caught_up, shown, waited_out};
use super::snapshot::{CollectionView, Shown, ShownById, Snapshot};
use crate::screens::Screens;
use crate::wire::{
    Changed, CollectionAsk, CollectionKey, CollectionPlace, CollectionRead, CollectionsRead,
    FeedObject, FeedPosition, FeedPositions, HeardEvent, KeptObject, OBJECT_KINDS, ObjectKind,
    Restart, collections_of, collections_touched, compare_places, member_kind, place_in,
};

/// The number each kind of object is worked out by, as the workspace said it (`ConnectionInfo.projections`).
pub type Projections = BTreeMap<String, i64>;

/// What a collection needs from the workspace: its newest part, an older page, or what moved in it since it was current.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Newest,
    Older { before: CollectionPlace },
    Since { cursor: i64, version: Option<i64> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    pub key: CollectionKey,
    pub want: Want,
}

/// An object as kept between runs, with where it holds for.
#[derive(Clone, Debug)]
pub struct KeptEntry {
    pub object: Arc<KeptObject>,
    pub holds: i64,
}

/// A collection as kept between runs: how much of it was held, and as of where.
#[derive(Clone, Debug)]
pub struct KeptCollection {
    pub key: CollectionKey,
    /// Where the part held begins; none for all of it.
    pub from: Option<Arc<CollectionPlace>>,
    pub version: Option<i64>,
    pub log: Option<String>,
    pub as_of: i64,
    pub stale_from: Option<i64>,
}

/// What the store keeps between runs (kept/kept.rs): where it stood, and what it held there.
#[derive(Clone, Debug, Default)]
pub struct KeptState {
    pub positions: Option<FeedPositions>,
    pub cursor: i64,
    pub projections: Projections,
    pub objects: Vec<KeptEntry>,
    pub collections: Vec<KeptCollection>,
}

/// What changed of what the store keeps since it was last kept (`keep`): where it stands, and the objects and
/// collections put or gone since, by key and by name. Whole, these are all of it, in place of what was kept: the first
/// time, and after a write that failed.
#[derive(Clone, Debug)]
pub struct KeptChanges {
    pub whole: bool,
    pub positions: Option<FeedPositions>,
    pub cursor: i64,
    pub projections: Projections,
    pub objects: Vec<KeptEntry>,
    pub objects_gone: Vec<String>,
    pub collections: Vec<KeptCollection>,
    pub collections_gone: Vec<String>,
}

impl KeptChanges {
    /// What it keeps, as a store opens on it: what a whole write keeps.
    pub fn into_state(self) -> KeptState {
        KeptState {
            positions: self.positions,
            cursor: self.cursor,
            projections: self.projections,
            objects: self.objects,
            collections: self.collections,
        }
    }
}

/// How many changes the store remembers it couldn't keep collections current through, for a read that lands behind them.
const REMEMBERED: usize = 4_096;

/// A change the store couldn't keep collections current through, and the collections it touched.
struct Touch {
    cursor: i64,
    names: Vec<String>,
}

/// Where the store stands in one log.
#[derive(Clone, Debug, PartialEq)]
struct Standpoint {
    sequence: i64,
    checkpoint: Option<String>,
}

/// Who hears the store, by the number it gave them.
pub type ListenerId = u64;

type Listener = Box<dyn FnMut(&Arc<Snapshot>) + Send>;
type HeardListener = Box<dyn FnMut() + Send>;

fn names_of_object(object: &KeptObject) -> Vec<String> {
    collections_of(object)
        .into_iter()
        .map(|one| one.key.name())
        .collect()
}

fn kind_of_key(key: &str) -> &str {
    key.split_once(':').map_or(key, |(kind, _)| kind)
}

fn id_of_key(key: &str) -> &str {
    key.split_once(':').map_or("", |(_, id)| id)
}

/// The same object shown, or none either time: a screen keeps the one it drew.
fn same_shown(a: Option<&Shown>, b: Option<&Shown>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// Out of date from a change it missed, where it held what was before it.
fn out_of_date(one: &mut Held, at: i64, dirty: &mut IndexSet<String>) {
    if !one.from.is_read() || one.stale_from.is_some() || at <= one.as_of {
        return;
    }
    one.stale_from = Some(at);
    dirty.insert(one.name.clone());
}

/// What was held of a collection goes: it is read afresh, and shows its outline meanwhile.
fn unread(one: &mut Held, dirty: &mut IndexSet<String>) {
    one.from = Start::Unread;
    one.stale_from = None;
    one.truncated = None;
    one.version = None;
    dirty.insert(one.name.clone());
}

fn found(one: &mut Held, missing: &mut HashSet<String>, dirty: &mut IndexSet<String>) {
    if !one.missing {
        return;
    }
    one.missing = false;
    missing.remove(&one.name);
    dirty.insert(one.name.clone());
}

/// A collection as kept between runs; none for one that must be read again whatever it held.
fn kept_of(one: &Held) -> Option<KeptCollection> {
    let from = match &one.from {
        Start::Unread => return None,
        Start::Whole => None,
        Start::At(place) => Some(place.clone()),
    };
    if one.truncated.is_some() {
        return None;
    }
    Some(KeptCollection {
        key: one.key.clone(),
        from,
        version: one.version,
        log: one.log.clone(),
        as_of: one.as_of,
        stale_from: one.stale_from,
    })
}

/// A collection kept as it stands: where it was read from, of which version and log, and as of when.
fn same_kept(before: Option<&KeptCollection>, now: Option<&KeptCollection>) -> bool {
    match (before, now) {
        (None, None) => true,
        (Some(before), Some(now)) => {
            before.version == now.version
                && before.log == now.log
                && before.as_of == now.as_of
                && before.stale_from == now.stale_from
                && match (&before.from, &now.from) {
                    (None, None) => true,
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
                    _ => false,
                }
        }
        _ => false,
    }
}

/// An object as shown now, in the snapshot under way.
fn shown_now(
    key: &str,
    cards: &ShownById,
    projects: &ShownById,
    items: &IndexMap<String, Arc<ShownById>>,
    thread_of: &HashMap<String, String>,
) -> Option<Shown> {
    let id = id_of_key(key);
    match kind_of_key(key) {
        "card" => cards.get(id).cloned(),
        "project" => projects.get(id).cloned(),
        _ => {
            let thread = thread_of.get(key).map_or("", String::as_str);
            items.get(thread).and_then(|by_id| by_id.get(id)).cloned()
        }
    }
}

/// A map of the snapshot under way, copied once, the first time it changes in the update.
fn writable<'a, T: Clone>(map: &'a mut Arc<T>, copied: &mut bool) -> &'a mut T {
    if !*copied {
        *copied = true;
        *map = Arc::new((**map).clone());
    }
    Arc::get_mut(map).expect("a map copied in this update is its own")
}

/// The store: one per workspace a client shows.
pub struct Store {
    synced: Synced,
    held: IndexMap<String, Held>,
    placement: Placement,
    /// Where each object shown is placed, by key: the collections and places it was put in.
    placed_of: HashMap<String, Vec<(String, CollectionPlace)>>,
    /// The thread each item shown is in, by key.
    thread_of: HashMap<String, String>,
    holdings: IndexMap<String, Holding>,
    /// How many presses held change each object, by key.
    pressed: HashMap<String, usize>,
    positions: IndexMap<String, Standpoint>,
    workspace_id: Option<String>,
    /// The newest change the feed brought, or a read said the workspace stood at as the store took its place from it.
    cursor: i64,
    /// The threads whose items the watch the store hears from sends: the rest are marked out of date as they change.
    watched: IndexSet<String>,
    /// The changes it couldn't keep collections current through, by cursor, the newest last, from `remembered_from` on.
    touches: VecDeque<Touch>,
    remembered_from: i64,
    projections: Projections,
    /// Counts the collections let go, in the order they were: which was let go longest ago.
    let_goes: u64,
    /// Counts the reads asked and the logs restarted, in the order they were: which came first.
    marks: i64,
    /// The reads under way, by mark, with where the feed stood as each was asked: none lands older than that.
    in_flight: HashMap<i64, i64>,
    /// How far what was said gone is forgotten: no read that lands can be older.
    pruned: i64,
    /// The collections the workspace has none of, by name: a change that touches one has it read again.
    missing: HashSet<String>,

    // What changed since it was last kept: all of it, until it is kept once or put back from what was.
    keep_whole: bool,
    unkept_standing: bool,
    unkept_objects: IndexSet<String>,
    unkept_collections: IndexSet<String>,
    /// Each collection as it was last kept, so that one shown again, or held as it was, isn't written again.
    kept_as: HashMap<String, KeptCollection>,

    snapshot: Arc<Snapshot>,
    listeners: IndexMap<ListenerId, Listener>,
    /// Who waits for the store to go on in the feed, whatever it moves.
    heard_listeners: IndexMap<ListenerId, HeardListener>,
    next_listener: ListenerId,
    screens: Screens,

    // What moved in the update under way.
    moved: Moved,
    dirty: IndexSet<String>,
    presses_moved: bool,
}

impl Default for Store {
    fn default() -> Store {
        Store::new()
    }
}

/// What a press is done with by, as the store says it (presses.rs).
struct SaidBy<'a> {
    store: &'a Store,
}

impl Said for SaidBy<'_> {
    fn made_at(&self, key: &str) -> Option<i64> {
        self.store.synced.made_at(key)
    }

    fn object(&self, key: &str) -> Option<&Arc<KeptObject>> {
        self.store.synced.get(key)
    }

    fn made_here(&self, edit: &Edit, holding: &Holding, at: i64) -> bool {
        self.store.made_here(edit, holding, at)
    }
}

/// What a held press does as the time passes, or its cause arrives.
enum Fate {
    Stays,
    TakenBack,
    Checked,
}

impl Store {
    pub fn new() -> Store {
        Store {
            synced: Synced::default(),
            held: IndexMap::new(),
            placement: Placement::default(),
            placed_of: HashMap::new(),
            thread_of: HashMap::new(),
            holdings: IndexMap::new(),
            pressed: HashMap::new(),
            positions: IndexMap::new(),
            workspace_id: None,
            cursor: 0,
            watched: IndexSet::new(),
            touches: VecDeque::new(),
            remembered_from: 0,
            projections: Projections::new(),
            let_goes: 0,
            marks: 0,
            in_flight: HashMap::new(),
            pruned: 0,
            missing: HashSet::new(),
            keep_whole: true,
            unkept_standing: true,
            unkept_objects: IndexSet::new(),
            unkept_collections: IndexSet::new(),
            kept_as: HashMap::new(),
            snapshot: Arc::new(Snapshot::default()),
            listeners: IndexMap::new(),
            heard_listeners: IndexMap::new(),
            next_listener: 0,
            screens: Screens::default(),
            moved: Moved::new(),
            dirty: IndexSet::new(),
            presses_moved: false,
        }
    }

    /// Whether the feed sends what moves a collection, where it sends objects at all.
    fn covers(&self, key: &CollectionKey) -> bool {
        match key {
            CollectionKey::Items { thread_id } => self.watched.contains(thread_id),
            _ => true,
        }
    }

    /// Whether the watch follows every thread a change can move the items of: its own, and its project's coordinator's.
    fn follows_all(&self, event: &Changed) -> bool {
        event
            .thread_id
            .as_ref()
            .is_none_or(|thread| self.watched.contains(thread))
            && self
                .synced
                .coordinators_of(event.project_id.as_deref())
                .iter()
                .all(|thread| self.watched.contains(thread))
    }

    fn collection(&mut self, key: &CollectionKey) -> &mut Held {
        self.held
            .entry(key.name())
            .or_insert_with(|| Held::new(key.clone()))
    }

    /// The log whose changes move a collection: a thread's project's, or the workspace's for a thread of none.
    fn log_of<'a>(one: &'a Held, workspace_id: Option<&'a str>) -> Option<&'a str> {
        match &one.key {
            CollectionKey::Items { .. } => one.log.as_deref().or(workspace_id),
            CollectionKey::Projects => workspace_id,
            CollectionKey::Open { project_id } | CollectionKey::Settled { project_id } => {
                Some(project_id)
            }
        }
    }

    /// A read of it failed, or answered what this client can't use, or left it needing what it asked.
    fn failing(&mut self, key: &CollectionKey) {
        let Some(one) = self.held.get_mut(&key.name()) else {
            return;
        };
        if one.failed {
            return;
        }
        one.failed = true;
        self.dirty.insert(one.name.clone());
    }

    /// What a collection needs: its newest part where none is read, or its log restarted; what it missed, where it is
    /// out of date or a press waits to see it read again; else nothing, nor for one the workspace has none of.
    fn needs_of(one: &Held) -> Option<Need> {
        let key = one.key.clone();
        if one.missing {
            return None;
        }
        if !one.from.is_read() || one.truncated.is_some() {
            return Some(Need {
                key,
                want: Want::Newest,
            });
        }
        if one.stale_from.is_none() && one.read_after > one.check_after {
            return None;
        }
        let from = one.stale_from.unwrap_or(one.as_of + 1);
        Some(match key {
            CollectionKey::Items { .. } => Need {
                key,
                want: Want::Since {
                    cursor: from - 1,
                    version: one.version,
                },
            },
            _ => Need {
                key,
                want: Want::Newest,
            },
        })
    }

    fn take_back(&mut self, command_id: &str) {
        let Some(holding) = self.holdings.shift_remove(command_id) else {
            return;
        };
        for edit in &holding.press.edits {
            let key = edit.key();
            let count = self
                .pressed
                .get(&key)
                .copied()
                .unwrap_or(1)
                .saturating_sub(1);
            if count == 0 {
                self.pressed.remove(&key);
            } else {
                self.pressed.insert(key.clone(), count);
            }
            self.moved.insert(key);
        }
        self.presses_moved = true;
    }

    /// The collections a press shows in: where each object it changes is, as synced and as shown, and where what it
    /// made goes.
    fn names_of_press(&self, press: &Press) -> IndexSet<String> {
        let mut names = IndexSet::new();
        for edit in &press.edits {
            let was = self.synced.get(&edit.key());
            let shown = (edit.to)(was);
            let made = if edit.made.is_some() {
                (edit.to)(None)
            } else {
                None
            };
            for object in [was.cloned(), shown, made].into_iter().flatten() {
                names.extend(names_of_object(&object));
            }
        }
        names
    }

    /// Whether each collection held of these is current through a change, or shows nothing yet.
    fn current_through(&self, names: &[String], at: i64) -> bool {
        names.iter().all(|name| match self.held.get(name) {
            None => true,
            Some(one) => !one.from.is_read() || one.stale_from.is_none_or(|stale| stale > at),
        })
    }

    /// Whether the workspace's own of what a press made is here, as new as the change at `at` that named the press.
    fn made_here(&self, edit: &Edit, holding: &Holding, at: i64) -> bool {
        let Some(made) = (edit.to)(None) else {
            return true;
        };
        let names = names_of_object(&made);
        for key in &holding.caused {
            if let Some(object) = self.synced.get(key)
                && object.kind() == made.kind()
                && names_of_object(object)
                    .iter()
                    .any(|name| names.contains(name))
            {
                return true;
            }
        }
        let made_as = match &edit.made {
            None | Some(Made::ByCause) => return self.current_through(&names, at),
            Some(Made::As(made_as)) => made_as,
        };
        // Shown nowhere yet: nothing shows it in the workspace's own place either.
        if names
            .iter()
            .all(|name| self.held.get(name).is_none_or(|one| !one.from.is_read()))
        {
            return true;
        }
        collections_of(&made).iter().any(|membership| {
            self.synced
                .under(&Parent::of_collection(&membership.key))
                .iter()
                .any(|key| {
                    self.synced.get(key).is_some_and(|object| {
                        made_as(object) && self.synced.made_at(key).unwrap_or(0) >= at
                    })
                })
        })
    }

    /// A press that waited out its time without its cause arriving: each collection held that it shows in is marked out
    /// of date and read again, and it goes in the update that brings that read. One shown in none goes now.
    fn check(&mut self, command_id: &str, now: u64) {
        let Some(holding) = self.holdings.get(command_id) else {
            return;
        };
        let names: Vec<String> = self
            .names_of_press(&holding.press)
            .into_iter()
            .filter(|name| self.held.get(name).is_some_and(|one| one.from.is_read()))
            .collect();
        if names.is_empty() {
            return self.take_back(command_id);
        }
        for name in &names {
            let one = self.held.get_mut(name).expect("a name kept above is held");
            one.check_after = one.check_after.max(self.marks);
            if one.stale_from.is_some() {
                continue;
            }
            one.stale_from = Some(one.as_of + 1);
            self.dirty.insert(name.clone());
        }
        let after = self.marks;
        if let Some(holding) = self.holdings.get_mut(command_id) {
            holding.standing = Standing::Checking {
                after,
                names,
                since: now,
            };
        }
    }

    /// Whether each collection a press waits to see read again was read by a read asked since, or shows nothing now.
    fn checked(&self, after: i64, names: &[String]) -> bool {
        names.iter().all(|name| match self.held.get(name) {
            None => true,
            Some(one) => !one.from.is_read() || one.read_after > after,
        })
    }

    /// Lets go each press whose cause arrived, or whose collections were read again once its time was out.
    fn let_go(&mut self, now: u64) {
        let commands: Vec<String> = self.holdings.keys().cloned().collect();
        for command_id in commands {
            let Some(holding) = self.holdings.get(&command_id) else {
                continue;
            };
            let fate = if caught_up(holding, &SaidBy { store: self }) {
                Fate::TakenBack
            } else if let Standing::Checking { after, names, .. } = &holding.standing {
                if self.checked(*after, names) || waited_out(holding, now) {
                    Fate::TakenBack
                } else {
                    Fate::Stays
                }
            } else if waited_out(holding, now) {
                Fate::Checked
            } else {
                Fate::Stays
            };
            match fate {
                Fate::Stays => {}
                Fate::TakenBack => self.take_back(&command_id),
                Fate::Checked => self.check(&command_id, now),
            }
        }
    }

    fn changed(&mut self, event: Changed, now: u64) {
        if let Some(position) = self.positions.get(&event.log) {
            // The one where the store stands, heard again from a watch begun there: passed over.
            if event.sequence == position.sequence
                && position.checkpoint.as_deref() == Some(event.checkpoint.as_str())
            {
                return;
            }
            // Any but the one after: the log went on without the store, or back under it, or is another history at the
            // same place. Its collections are read again from that change.
            if event.sequence != position.sequence + 1 {
                let why = if event.sequence > position.sequence {
                    "moved"
                } else {
                    "mismatch"
                };
                return self.restart(Restart {
                    log: event.log.clone(),
                    why: why.into(),
                    position: Some(FeedPosition {
                        log: event.log,
                        sequence: event.sequence,
                        checkpoint: Some(event.checkpoint),
                    }),
                });
            }
        }
        self.positions.insert(
            event.log.clone(),
            Standpoint {
                sequence: event.sequence,
                checkpoint: Some(event.checkpoint.clone()),
            },
        );
        self.unkept_standing = true;
        self.cursor = self.cursor.max(event.cursor);
        for object in event.objects.iter().flatten() {
            self.synced
                .put(object, &mut self.moved, object.at().max(event.cursor));
        }
        if let Some(command) = &event.command
            && let Some(holding) = self.holdings.get_mut(command)
        {
            for object in event.objects.iter().flatten() {
                holding.caused.insert(object.key());
            }
            if !matches!(holding.standing, Standing::Named { .. }) {
                holding.standing = Standing::Named {
                    cursor: event.cursor,
                    since: now,
                };
            }
        }
        // What it touched that no object it came with says: all of it where it came with none (the workspace couldn't
        // tell, or sent none of what was asked); with objects, only a thread's items the watch doesn't follow, worked
        // out only where it may touch one.
        let sent = event.objects.is_some();
        let touched = if !sent || !self.follows_all(&event) || !self.missing.is_empty() {
            collections_touched(&event, |project| self.synced.coordinators_of(project))
        } else {
            Vec::new()
        };
        let mut missed: Vec<CollectionKey> = touched
            .iter()
            .filter(|key| !sent || !self.covers(key))
            .cloned()
            .collect();
        // A change to the thread itself can move its conversation's version, which no object says.
        if event.aggregate_type == "thread" {
            missed.push(CollectionKey::items(event.aggregate_id.clone()));
        }
        let mut names: Vec<String> = Vec::new();
        for key in &missed {
            let name = key.name();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        if !names.is_empty() {
            self.touches.push_back(Touch {
                cursor: event.cursor,
                names: names.clone(),
            });
            if self.touches.len() > REMEMBERED {
                self.remembered_from = self.touches.pop_front().map_or(0, |touch| touch.cursor) + 1;
            }
        }
        for name in &names {
            if let Some(one) = self.held.get_mut(name) {
                out_of_date(one, event.cursor, &mut self.dirty);
            }
        }
        // One the workspace had none of may be there now.
        if !self.missing.is_empty() {
            for key in &touched {
                if let Some(one) = self.held.get_mut(&key.name()) {
                    found(one, &mut self.missing, &mut self.dirty);
                }
            }
        }
    }

    /// A log the workspace can't go on with from where the store stood: each collection it moves shows what it held, out
    /// of date, until its newest part is read again, which takes the place of all of it. One from another database may
    /// be of an order gone back: every collection is read again, and what the store remembers by the order goes.
    fn restart(&mut self, event: Restart) {
        match event.position {
            None => {
                self.positions.shift_remove(&event.log);
            }
            Some(position) => {
                self.positions.insert(
                    event.log.clone(),
                    Standpoint {
                        sequence: position.sequence,
                        checkpoint: position.checkpoint,
                    },
                );
            }
        }
        self.unkept_standing = true;
        self.truncate(if event.why == "elsewhere" {
            None
        } else {
            Some(&event.log)
        });
    }

    /// Truncates the collections a log moves; every one, where the order itself may have gone back (no log).
    fn truncate(&mut self, log: Option<&str>) {
        self.marks += 1;
        if log.is_none() {
            self.cursor = 0;
            self.touches.clear();
            self.remembered_from = 0;
            self.pruned = 0;
            self.synced.forget_order();
        }
        let workspace_id = self.workspace_id.as_deref();
        for one in self.held.values_mut() {
            // The projects count each project's settled cards, which the log moves; a thread not read yet may be of
            // the log.
            let moves = log.is_none()
                || one.key == CollectionKey::Projects
                || (log.is_some() && Store::log_of(one, workspace_id) == log)
                || (!one.from.is_read() && one.log.is_none());
            if !moves {
                continue;
            }
            // Read before, or being read: a read asked before now can't stand for what the log missed.
            one.truncated = Some(self.marks);
            if one.from.is_read() && one.stale_from.is_none() {
                one.stale_from = Some(one.as_of + 1);
            }
            if log.is_none() {
                one.as_of = 0;
            }
            found(one, &mut self.missing, &mut self.dirty);
            self.dirty.insert(one.name.clone());
        }
    }

    /// A read that lands behind the feed: of the changes between that the feed couldn't keep it current through, the
    /// first leaves it out of date; where the store remembers none so far back, it is out of date from just after the
    /// read.
    fn behind(&mut self, name: &str, at: i64) -> bool {
        if at >= self.cursor {
            return false;
        }
        let first = if at + 1 < self.remembered_from {
            Some(at + 1)
        } else {
            self.touches
                .iter()
                .find(|touch| touch.cursor > at && touch.names.iter().any(|one| one == name))
                .map(|touch| touch.cursor)
        };
        let Some(first) = first else { return false };
        if let Some(one) = self.held.get_mut(name) {
            one.stale_from = Some(first);
        }
        self.dirty.insert(name.to_owned());
        true
    }

    /// A part of a collection read: it takes the place of what was held there, and what it no longer has goes.
    #[allow(clippy::too_many_arguments)]
    fn range(
        &mut self,
        ask: &CollectionAsk,
        members: &[FeedObject],
        from: Option<Arc<CollectionPlace>>,
        version: Option<i64>,
        log: &Option<String>,
        restarted: bool,
        at: i64,
        mark: i64,
    ) {
        let name = ask.key.name();
        let parent = Parent::of_collection(&ask.key);
        // Forgotten while it was read.
        let Some(one) = self.held.get_mut(&name) else {
            return;
        };
        let newest = ask.before.is_none();
        if !newest && (!one.from.is_read() || one.truncated.is_some() || version != one.version) {
            // An older page of what is held no more, or of another version: what it needs is its newest.
            if one.from.is_read() && version != one.version {
                unread(one, &mut self.dirty);
            }
            return;
        }
        if newest && let Some(truncated) = one.truncated {
            // Asked before the log restarted: it can't stand for what the log missed.
            if mark <= truncated {
                return;
            }
            // Read again whole: what it held goes as what it holds now arrives, but what the feed brought since.
            for key in self.synced.under(&parent) {
                let Some(object) = self.synced.get(&key) else {
                    continue;
                };
                if place_in(&ask.key, object).is_none() {
                    continue;
                }
                if self.synced.heard_at(&key).unwrap_or(0) <= at {
                    self.synced.let_go(&key, &mut self.moved);
                }
            }
            let one = self.held.get_mut(&name).expect("held above");
            one.from = Start::Unread;
            one.truncated = None;
            one.as_of = 0;
        }
        let one = self.held.get_mut(&name).expect("held above");
        if one.from.is_read() && version != one.version {
            unread(one, &mut self.dirty);
        }
        let moved_on = !one.from.is_read() || at > one.as_of;
        let afresh = !one.from.is_read() || restarted || one.stale_from.is_some();
        for member in members {
            self.synced
                .put(member, &mut self.moved, member.at().max(at));
        }
        // What the part read no longer has, where it holds for no later than the read, goes.
        let kept: HashSet<String> = members.iter().map(FeedObject::key).collect();
        for key in self.synced.under(&parent) {
            if kept.contains(&key) {
                continue;
            }
            let Some(object) = self.synced.get(&key) else {
                continue;
            };
            let Some(place) = place_in(&ask.key, object) else {
                continue;
            };
            if from
                .as_ref()
                .is_some_and(|from| compare_places(&place, from).is_lt())
            {
                continue;
            }
            if ask
                .before
                .as_ref()
                .is_some_and(|before| compare_places(&place, before).is_ge())
            {
                continue;
            }
            self.synced.drop_read(&key, at, &mut self.moved);
        }
        let one = self.held.get_mut(&name).expect("held above");
        let read_from = Start::read(from);
        one.from = if (newest && afresh) || !one.from.is_read() {
            read_from
        } else {
            further_back(std::mem::replace(&mut one.from, Start::Unread), read_from)
        };
        one.version = version;
        one.log = log.clone();
        one.failed = false;
        found(one, &mut self.missing, &mut self.dirty);
        if newest {
            one.stale_from = None;
            one.as_of = one.as_of.max(at);
            one.read_after = one.read_after.max(mark);
            if self.behind(&name, at)
                && moved_on
                && let Some(one) = self.held.get_mut(&name)
            {
                one.behind_after = mark;
            }
        }
        self.dirty.insert(name);
    }

    /// What moved in a collection since it was current: each member as it is now, and it is current again.
    fn caught_up_to(
        &mut self,
        ask: &CollectionAsk,
        members: &[FeedObject],
        version: Option<i64>,
        at: i64,
        mark: i64,
    ) {
        let name = ask.key.name();
        let Some(one) = self.held.get_mut(&name) else {
            return;
        };
        // Let go or truncated meanwhile: what it needs is its newest.
        if !one.from.is_read() || one.truncated.is_some() {
            return;
        }
        if version != one.version {
            unread(one, &mut self.dirty);
            return;
        }
        for member in members {
            self.synced
                .put(member, &mut self.moved, member.at().max(at));
        }
        let one = self.held.get_mut(&name).expect("held above");
        let moved_on = at > one.as_of;
        one.stale_from = None;
        one.as_of = one.as_of.max(at);
        one.read_after = one.read_after.max(mark);
        one.failed = false;
        if self.behind(&name, at)
            && moved_on
            && let Some(one) = self.held.get_mut(&name)
        {
            one.behind_after = mark;
        }
        self.dirty.insert(name);
    }

    /// The workspace has no such thread or project: what was held of it goes, and it shows as not read, asked again only
    /// once a screen holds it anew or a change touches it. Never as empty: an empty one is one the workspace has.
    fn not_found(&mut self, ask: &CollectionAsk, at: i64, mark: i64) {
        let name = ask.key.name();
        let Some(one) = self.held.get_mut(&name) else {
            return;
        };
        // An older page of one gone: its newest read says so.
        if ask.before.is_some() {
            return unread(one, &mut self.dirty);
        }
        if one.truncated.is_some_and(|truncated| mark <= truncated) {
            return;
        }
        for key in self.synced.under(&Parent::of_collection(&ask.key)) {
            if self
                .synced
                .get(&key)
                .is_some_and(|object| place_in(&ask.key, object).is_some())
            {
                self.synced.drop_read(&key, at, &mut self.moved);
            }
        }
        let one = self.held.get_mut(&name).expect("held above");
        unread(one, &mut self.dirty);
        one.missing = true;
        self.missing.insert(name);
        one.failed = false;
        one.read_after = one.read_after.max(mark);
    }

    /// The update made: what is shown worked out again where it moved, the snapshot made anew where it changed, and
    /// told.
    fn commit(&mut self) {
        let keys = std::mem::take(&mut self.moved);
        let mut names = std::mem::take(&mut self.dirty);
        let presses_changed = std::mem::replace(&mut self.presses_moved, false);
        // What was said gone is forgotten as far as no read under way can land older.
        let floor = self
            .in_flight
            .values()
            .fold(self.cursor, |floor, at| floor.min(*at));
        if floor > self.pruned {
            self.synced.prune(floor + 1);
            self.pruned = floor;
        }
        if keys.is_empty() && names.is_empty() && !presses_changed {
            return;
        }
        for key in &keys {
            self.unkept_objects.insert(key.clone());
        }
        for name in &names {
            let now = self.held.get(name).and_then(kept_of);
            if same_kept(self.kept_as.get(name), now.as_ref()) {
                self.unkept_collections.shift_remove(name);
            } else {
                self.unkept_collections.insert(name.clone());
            }
        }

        // Each map is copied once, the first time it changes in the update, and a thread's items the same.
        let before = self.snapshot.clone();
        let mut cards = before.cards.clone();
        let mut projects = before.projects.clone();
        let mut items = before.items.clone();
        let mut collections = before.collections.clone();
        let (mut cards_copied, mut projects_copied, mut items_copied, mut collections_copied) =
            (false, false, false, false);
        let mut threads_copied: IndexSet<String> = IndexSet::new();

        for key in &keys {
            let id = id_of_key(key);
            let next = if self.pressed.contains_key(key) {
                shown(key, self.synced.get(key), self.holdings.values())
            } else {
                self.synced.get(key).cloned()
            };
            let now = shown_now(key, &cards, &projects, &items, &self.thread_of);
            if same_shown(next.as_ref(), now.as_ref()) {
                continue;
            }
            match kind_of_key(key) {
                "card" => {
                    let map = writable(&mut cards, &mut cards_copied);
                    match &next {
                        Some(object) if object.kind() == ObjectKind::Card => {
                            map.insert(id.to_owned(), object.clone());
                        }
                        _ => {
                            map.shift_remove(id);
                        }
                    }
                }
                "project" => {
                    let map = writable(&mut projects, &mut projects_copied);
                    match &next {
                        Some(object) if object.kind() == ObjectKind::Project => {
                            map.insert(id.to_owned(), object.clone());
                        }
                        _ => {
                            map.shift_remove(id);
                        }
                    }
                }
                _ => {
                    let next_thread = next
                        .as_ref()
                        .filter(|object| object.kind() == ObjectKind::Item)
                        .and_then(|object| object.thread_id());
                    if let Some(was) = self.thread_of.get(key).cloned()
                        && next_thread != Some(was.as_str())
                    {
                        thread(&mut items, &mut items_copied, &mut threads_copied, &was)
                            .shift_remove(id);
                        self.thread_of.remove(key);
                    }
                    if let (Some(object), Some(thread_id)) = (&next, next_thread) {
                        let thread_id = thread_id.to_owned();
                        thread(
                            &mut items,
                            &mut items_copied,
                            &mut threads_copied,
                            &thread_id,
                        )
                        .insert(id.to_owned(), object.clone());
                        self.thread_of.insert(key.clone(), thread_id);
                    }
                }
            }
            for (name, place) in self.placed_of.remove(key).unwrap_or_default() {
                self.placement.remove(
                    &name,
                    &Placed {
                        place,
                        key: key.clone(),
                    },
                );
                names.insert(name);
            }
            let places: Vec<(String, CollectionPlace)> = next
                .as_ref()
                .map(|object| {
                    collections_of(object)
                        .into_iter()
                        .map(|one| (one.key.name(), one.place))
                        .collect()
                })
                .unwrap_or_default();
            for (name, place) in &places {
                self.placement.add(
                    name,
                    Placed {
                        place: place.clone(),
                        key: key.clone(),
                    },
                );
                names.insert(name.clone());
            }
            if !places.is_empty() {
                self.placed_of.insert(key.clone(), places);
            }
        }
        for thread_id in &threads_copied {
            if items.get(thread_id).is_some_and(|by_id| by_id.is_empty()) {
                writable(&mut items, &mut items_copied).shift_remove(thread_id);
            }
        }

        for name in &names {
            let Some(one) = self.held.get(name) else {
                if collections.contains_key(name) {
                    writable(&mut collections, &mut collections_copied).shift_remove(name);
                }
                continue;
            };
            let members = self
                .placement
                .from(name, &one.from)
                .iter()
                .filter_map(|placed| {
                    shown_now(&placed.key, &cards, &projects, &items, &self.thread_of)
                })
                .collect();
            let view = CollectionView {
                key: one.key.clone(),
                members,
                from: one.from.clone(),
                read: one.from.is_read(),
                whole: matches!(one.from, Start::Whole),
                stale: one.stale_from.is_some(),
                failed: one.failed,
                missing: one.missing,
                version: one.version,
            };
            if collections
                .get(name)
                .is_some_and(|before| before.alike(&view))
            {
                continue;
            }
            writable(&mut collections, &mut collections_copied)
                .insert(name.clone(), Arc::new(view));
        }

        let presses = if presses_changed {
            Arc::new(self.holdings.keys().cloned().collect())
        } else {
            before.presses.clone()
        };
        if Arc::ptr_eq(&cards, &before.cards)
            && Arc::ptr_eq(&projects, &before.projects)
            && Arc::ptr_eq(&items, &before.items)
            && Arc::ptr_eq(&collections, &before.collections)
            && Arc::ptr_eq(&presses, &before.presses)
        {
            return;
        }
        self.snapshot = Arc::new(Snapshot {
            cards,
            projects,
            items,
            collections,
            presses,
        });
        let snapshot = self.snapshot.clone();
        for listener in self.listeners.values_mut() {
            listener(&snapshot);
        }
    }

    fn positions_now(&self) -> Option<FeedPositions> {
        let workspace_id = self.workspace_id.clone()?;
        let logs = self
            .positions
            .iter()
            .map(|(log, place)| FeedPosition {
                log: log.clone(),
                sequence: place.sequence,
                checkpoint: place.checkpoint.clone(),
            })
            .collect();
        Some(FeedPositions { workspace_id, logs })
    }

    // What a screen, or what drives the store, reads and says.

    /// Tells `listener` each time the store moves, with what it shows now.
    pub fn subscribe(
        &mut self,
        listener: impl FnMut(&Arc<Snapshot>) + Send + 'static,
    ) -> ListenerId {
        self.next_listener += 1;
        self.listeners
            .insert(self.next_listener, Box::new(listener));
        self.next_listener
    }

    pub fn unsubscribe(&mut self, id: ListenerId) {
        self.listeners.shift_remove(&id);
    }

    /// The store at this moment: the same `Arc` while nothing it shows moved.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.clone()
    }

    /// Each screen's view of this store, made once for its key (screens/selectors.rs).
    pub fn screens(&self) -> &Screens {
        &self.screens
    }

    /// Calls `listener` each time the store has taken in a batch of the feed, though nothing a screen reads moved: what
    /// waits for the store to stand as far on as a read beside it (`cursor`) hears it go on.
    pub fn on_heard(&mut self, listener: impl FnMut() + Send + 'static) -> ListenerId {
        self.next_listener += 1;
        self.heard_listeners
            .insert(self.next_listener, Box::new(listener));
        self.next_listener
    }

    pub fn stop_hearing(&mut self, id: ListenerId) {
        self.heard_listeners.shift_remove(&id);
    }

    /// A batch of the feed, whole: its objects, what it couldn't send objects for, the logs restarted and the presses it
    /// let go.
    pub fn heard(&mut self, events: Vec<HeardEvent>, now: u64) {
        for event in events {
            match event {
                HeardEvent::Changed(event) => self.changed(event, now),
                HeardEvent::SnapshotRequired(event) => self.restart(event),
                HeardEvent::Other => {}
            }
        }
        self.let_go(now);
        self.commit();
        for listener in self.heard_listeners.values_mut() {
            listener();
        }
    }

    /// Where the store stands as a read is asked, which it is given back with the answer: a read asked before a log
    /// restarted can't stand for what the log missed. Until it lands or fails, nothing said gone since the feed stood
    /// here is forgotten: it may land that old.
    pub fn mark(&mut self) -> i64 {
        self.marks += 1;
        self.in_flight.insert(self.marks, self.cursor);
        self.marks
    }

    /// Collections read, whole, as asked (`sent`, its mark; a mark of its own where none is given): each part takes the
    /// place of what was held there. One the workspace has none of shows as not read; one answered in a way this client
    /// doesn't know, as failed.
    pub fn read(
        &mut self,
        asks: &[CollectionAsk],
        answer: CollectionsRead,
        now: u64,
        sent: Option<i64>,
    ) {
        let mark = sent.unwrap_or_else(|| {
            self.marks += 1;
            self.marks
        });
        self.in_flight.remove(&mark);
        // The first read says where the watch starts, and the store stands there: a read that lands older is behind
        // it. A later one says nothing of it: a log begun since comes on the feed from its start, and one the store
        // holds no place in is read again (`unheld`).
        if self.workspace_id.is_none() {
            self.workspace_id = Some(answer.positions.workspace_id.clone());
            for position in &answer.positions.logs {
                self.positions.insert(
                    position.log.clone(),
                    Standpoint {
                        sequence: position.sequence,
                        checkpoint: position.checkpoint.clone(),
                    },
                );
            }
            self.cursor = self.cursor.max(answer.cursor);
            self.remembered_from = self.remembered_from.max(answer.cursor + 1);
            self.unkept_standing = true;
        }
        let mut collections = answer.collections.into_iter();
        for ask in asks {
            match collections.next() {
                Some(CollectionRead::Range {
                    members,
                    from,
                    version,
                    log,
                    restarted,
                }) => self.range(
                    ask,
                    &members,
                    from.map(Arc::new),
                    version,
                    &log,
                    restarted.is_some(),
                    answer.cursor,
                    mark,
                ),
                Some(CollectionRead::Changes {
                    members, version, ..
                }) => self.caught_up_to(ask, &members, version, answer.cursor, mark),
                Some(CollectionRead::NotFound) => self.not_found(ask, answer.cursor, mark),
                Some(CollectionRead::Unknown) | None => self.failing(&ask.key),
            }
        }
        self.let_go(now);
        self.commit();
    }

    /// A read that never landed: what it asked waits to be asked again, and shows as failed meanwhile.
    pub fn failed(&mut self, asks: &[CollectionAsk], sent: i64) {
        self.in_flight.remove(&sent);
        for ask in asks {
            self.failing(&ask.key);
        }
        self.commit();
    }

    /// A read landed and left a collection needing what it asked: it waits to be asked again, and shows as failed
    /// meanwhile.
    pub fn stuck(&mut self, key: &CollectionKey) {
        self.failing(key);
        self.commit();
    }

    /// The threads whose items the watch it hears from now on sends.
    pub fn watching(&mut self, threads: impl IntoIterator<Item = String>) {
        self.watched = threads.into_iter().collect();
    }

    pub fn watched(&self) -> &IndexSet<String> {
        &self.watched
    }

    /// Shows a press at once, over what the workspace last said, until what it caused arrives.
    pub fn press(&mut self, press: Press, now: u64) {
        if self.holdings.contains_key(&press.command_id) {
            return;
        }
        for edit in &press.edits {
            let key = edit.key();
            *self.pressed.entry(key.clone()).or_insert(0) += 1;
            self.moved.insert(key);
        }
        self.holdings.insert(
            press.command_id.clone(),
            Holding {
                press,
                standing: Standing::Sent { since: now },
                caused: HashSet::new(),
            },
        );
        self.presses_moved = true;
        self.commit();
    }

    /// The workspace took a press: it waits for what it caused or, named by nothing, for its time.
    pub fn answered(&mut self, command_id: &str, now: u64) {
        if let Some(holding) = self.holdings.get_mut(command_id)
            && matches!(holding.standing, Standing::Sent { .. })
        {
            holding.standing = Standing::Answered { since: now };
        }
        self.let_go(now);
        self.commit();
    }

    /// The workspace refused a press, by a code: what it showed is taken back at once.
    pub fn refused(&mut self, command_id: &str) {
        self.take_back(command_id);
        self.commit();
    }

    /// A press lost on the way, whether the workspace has it unknown: it stays, until it is named or its time is out.
    pub fn lost(&mut self, command_id: &str, now: u64) {
        if let Some(holding) = self.holdings.get_mut(command_id)
            && matches!(holding.standing, Standing::Sent { .. })
        {
            holding.standing = Standing::Lost { since: now };
        }
        self.let_go(now);
        self.commit();
    }

    /// The time passed: each press that waited out its time has its collections read again, or goes.
    pub fn tick(&mut self, now: u64) {
        self.let_go(now);
        self.commit();
    }

    /// When the next press held waits out its time, if one waits.
    pub fn next_wait(&self) -> Option<u64> {
        self.holdings
            .values()
            .map(|holding| holding.standing.since() + holding.standing.wait())
            .min()
    }

    /// What the presses that waited out their time need read again, of the collections no screen holds now.
    pub fn checks(&self) -> Vec<Need> {
        let mut names: IndexSet<&String> = IndexSet::new();
        for holding in self.holdings.values() {
            if let Standing::Checking {
                names: checking, ..
            } = &holding.standing
            {
                names.extend(checking);
            }
        }
        names
            .into_iter()
            .filter_map(|name| {
                self.held
                    .get(name)
                    .filter(|one| one.holders == 0)
                    .and_then(Store::needs_of)
            })
            .collect()
    }

    /// A screen holds a collection, which is shown from then, read or not; one the workspace had none of is asked
    /// again.
    pub fn hold(&mut self, key: &CollectionKey) {
        let name = key.name();
        self.collection(key);
        let one = self.held.get_mut(&name).expect("made above");
        one.holders += 1;
        if one.holders == 1 {
            found(one, &mut self.missing, &mut self.dirty);
            self.dirty.insert(name);
            self.commit();
        }
    }

    /// A screen lets a collection go: it is kept, as it was, until it is held again or forgotten.
    pub fn release(&mut self, key: &CollectionKey) {
        let Some(one) = self.held.get_mut(&key.name()) else {
            return;
        };
        if one.holders == 0 {
            return;
        }
        one.holders -= 1;
        self.let_goes += 1;
        one.used_at = self.let_goes;
    }

    /// A kept collection goes, with the objects only it held: a thread's items, all of them; a project's cards, those
    /// in it and in no other collection kept. Those the feed brought of no collection stay, as Home reads its calls.
    pub fn forget(&mut self, key: &CollectionKey) {
        let name = key.name();
        match self.held.get(&name) {
            Some(one) if one.holders == 0 => {}
            _ => return,
        }
        self.held.shift_remove(&name);
        self.missing.remove(&name);
        for object_key in self.synced.under(&Parent::of_collection(key)) {
            let Some(object) = self.synced.get(&object_key) else {
                continue;
            };
            let names = names_of_object(object);
            let only_here = names.contains(&name)
                && !names
                    .iter()
                    .any(|other| *other != name && self.held.contains_key(other));
            if matches!(key, CollectionKey::Items { .. }) || only_here {
                self.synced.let_go(&object_key, &mut self.moved);
            }
        }
        self.dirty.insert(name);
        self.commit();
    }

    /// What a collection needs from the workspace to be current: nothing, where it is, or the workspace has none of it.
    pub fn needs(&self, key: &CollectionKey) -> Option<Need> {
        match self.held.get(&key.name()) {
            None => Some(Need {
                key: key.clone(),
                want: Want::Newest,
            }),
            Some(one) => Store::needs_of(one),
        }
    }

    /// What its next older page needs: none where it holds all of it, or holds none yet.
    pub fn older(&self, key: &CollectionKey) -> Option<Need> {
        let one = self.held.get(&key.name())?;
        match &one.from {
            Start::At(place) if one.truncated.is_none() => Some(Need {
                key: key.clone(),
                want: Want::Older {
                    before: (**place).clone(),
                },
            }),
            _ => None,
        }
    }

    /// Whether a read of a collection asked at `sent` (`mark`) was overtaken by the time it landed, so that what it
    /// still needs isn't the same asked again: its log restarted since, which the read can't stand for; a press that
    /// waited out its time asked for it read again since; or the read moved it on, but landed behind where the store
    /// stood, out of date from a change it came before.
    pub fn overtaken(&self, key: &CollectionKey, sent: i64) -> bool {
        self.held.get(&key.name()).is_some_and(|one| {
            one.truncated.is_some_and(|after| after >= sent)
                || one.check_after >= sent
                || one.behind_after >= sent
        })
    }

    /// How many screens hold a collection.
    pub fn holders(&self, key: &CollectionKey) -> u32 {
        self.held.get(&key.name()).map_or(0, |one| one.holders)
    }

    /// The workspace refused where the store stands whole, its places another workspace's or another database's: it
    /// starts over, every collection showing what it held until it is read again, and the watch goes on from where
    /// those reads stand.
    pub fn start_over(&mut self) {
        self.workspace_id = None;
        self.positions.clear();
        self.unkept_standing = true;
        self.truncate(None);
        self.commit();
    }

    /// The collections screens hold.
    pub fn holding(&self) -> Vec<CollectionKey> {
        self.held
            .values()
            .filter(|one| one.holders > 0)
            .map(|one| one.key.clone())
            .collect()
    }

    /// The collections kept that no screen holds, let go longest ago first.
    pub fn kept(&self) -> Vec<CollectionKey> {
        let mut kept: Vec<&Held> = self.held.values().filter(|one| one.holders == 0).collect();
        kept.sort_by_key(|one| one.used_at);
        kept.into_iter().map(|one| one.key.clone()).collect()
    }

    /// Where the store stands in each of the workspace's logs; none before anything was read.
    pub fn positions(&self) -> Option<FeedPositions> {
        self.positions_now()
    }

    pub fn cursor(&self) -> i64 {
        self.cursor
    }

    /// How many objects it keeps as gone, for a read that may land older: what a test holds to forgetting them.
    pub fn kept_gone(&self) -> usize {
        self.synced.gone_count()
    }

    /// The numbers each kind is worked out by, as the workspace says them: a kind whose number moved is let go, and read
    /// afresh.
    pub fn projections(&mut self, said: &Projections) {
        for kind in OBJECT_KINDS {
            let (Some(was), Some(now)) = (self.projections.get(kind), said.get(kind)) else {
                continue;
            };
            if was == now {
                continue;
            }
            let kind = ObjectKind::from_name(kind).expect("one of the object kinds");
            self.synced.let_kind(kind, &mut self.moved);
            for one in self.held.values_mut() {
                if member_kind(&one.key) == kind {
                    unread(one, &mut self.dirty);
                }
            }
        }
        if OBJECT_KINDS.iter().any(|kind| {
            said.get(*kind)
                .is_some_and(|now| self.projections.get(*kind) != Some(now))
        }) {
            self.unkept_standing = true;
        }
        self.projections
            .extend(said.iter().map(|(kind, number)| (kind.clone(), *number)));
        self.commit();
    }

    /// Whether anything changed since it was last kept.
    pub fn unkept(&self) -> bool {
        self.keep_whole
            || self.unkept_standing
            || !self.unkept_objects.is_empty()
            || !self.unkept_collections.is_empty()
    }

    /// What changed since it was last kept, which is then kept: all of it, the first time and after a write that
    /// failed.
    pub fn keep(&mut self) -> KeptChanges {
        let whole = self.keep_whole;
        let mut objects = Vec::new();
        let mut objects_gone = Vec::new();
        let mut collections = Vec::new();
        let mut collections_gone = Vec::new();
        if whole {
            self.kept_as.clear();
            for entry in self.synced.entries() {
                objects.push(KeptEntry {
                    object: entry.object.clone(),
                    holds: entry.holds,
                });
            }
            for one in self.held.values() {
                let Some(kept) = kept_of(one) else { continue };
                self.kept_as.insert(one.name.clone(), kept.clone());
                collections.push(kept);
            }
        } else {
            for key in &self.unkept_objects {
                match self.synced.entry(key) {
                    None => objects_gone.push(key.clone()),
                    Some(entry) => objects.push(KeptEntry {
                        object: entry.object.clone(),
                        holds: entry.holds,
                    }),
                }
            }
            for name in &self.unkept_collections {
                match self.held.get(name).and_then(kept_of) {
                    None => {
                        collections_gone.push(name.clone());
                        self.kept_as.remove(name);
                    }
                    Some(kept) => {
                        self.kept_as.insert(name.clone(), kept.clone());
                        collections.push(kept);
                    }
                }
            }
        }
        self.keep_whole = false;
        self.unkept_standing = false;
        self.unkept_objects.clear();
        self.unkept_collections.clear();
        KeptChanges {
            whole,
            positions: self.positions_now(),
            cursor: self.cursor,
            projections: self.projections.clone(),
            objects,
            objects_gone,
            collections,
            collections_gone,
        }
    }

    /// The last write of what changed failed: the next keeps all of it.
    pub fn keep_again_whole(&mut self) {
        self.keep_whole = true;
    }

    /// What was kept, put back before anything is heard: what changed since, the feed says from where it stood.
    pub fn restore(&mut self, state: KeptState) {
        self.workspace_id = state
            .positions
            .as_ref()
            .map(|positions| positions.workspace_id.clone());
        for position in state.positions.iter().flat_map(|positions| &positions.logs) {
            self.positions.insert(
                position.log.clone(),
                Standpoint {
                    sequence: position.sequence,
                    checkpoint: position.checkpoint.clone(),
                },
            );
        }
        self.cursor = state.cursor;
        self.remembered_from = state.cursor + 1;
        self.projections = state.projections;
        for entry in &state.objects {
            self.synced.put(
                &FeedObject::Kept(entry.object.clone()),
                &mut self.moved,
                entry.holds,
            );
        }
        for kept in state.collections {
            let name = kept.key.name();
            self.collection(&kept.key);
            let one = self.held.get_mut(&name).expect("made above");
            one.from = Start::read(kept.from.clone());
            one.version = kept.version;
            one.log = kept.log.clone();
            one.as_of = kept.as_of;
            one.stale_from = kept.stale_from;
            self.dirty.insert(name.clone());
            self.kept_as.insert(name, kept);
        }
        self.commit();
        // What is kept is what was put back.
        self.keep_whole = false;
        self.unkept_standing = false;
        self.unkept_objects.clear();
        self.unkept_collections.clear();
    }
}

/// A thread's items in the snapshot under way, copied once in the update, the thread put in the items as it is.
fn thread<'a>(
    items: &'a mut Arc<IndexMap<String, Arc<ShownById>>>,
    items_copied: &mut bool,
    threads_copied: &mut IndexSet<String>,
    thread_id: &str,
) -> &'a mut ShownById {
    let items = writable(items, items_copied);
    if threads_copied.insert(thread_id.to_owned()) {
        let by_id = items
            .get(thread_id)
            .map(|by_id| (**by_id).clone())
            .unwrap_or_default();
        items.insert(thread_id.to_owned(), Arc::new(by_id));
    }
    Arc::get_mut(items.get_mut(thread_id).expect("put in above"))
        .expect("a thread copied in this update is its own")
}
