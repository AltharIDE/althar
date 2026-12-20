//! The objects as the workspace last said them (docs/plans/sync.md, 1.2): by kind and id, each the newest by where the
//! workspace's order stood as it was made (`at`), a read's members as new as the read. Gone is an object too: what the
//! workspace said is gone is kept as gone from then, so an older read that still had it doesn't bring it back, until no
//! read that old can land (`prune`). Each is found by its parent too, a thread's items by the thread and a project's
//! cards by the project, which a read checks what it no longer has against; and each project's coordinator's thread by
//! its project.
//!
//! Every map here keeps the order things were put in, as JavaScript's do: what the store gives back in order (what it
//! keeps between runs, what moved) is in the same order as the TypeScript store's.

use std::collections::HashMap;
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};

use crate::wire::{CollectionKey, FeedObject, KeptObject, ObjectKind};

/// The keys whose object moved in one update, in the order they moved.
pub type Moved = IndexSet<String>;

/// The parent an object is found by: a thread, for its items; a project, for its cards; or the projects.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Parent {
    Thread(String),
    Project(String),
    Projects,
}

impl Parent {
    /// The parent a collection's members are found by.
    pub fn of_collection(key: &CollectionKey) -> Parent {
        match key {
            CollectionKey::Items { thread_id } => Parent::Thread(thread_id.clone()),
            CollectionKey::Projects => Parent::Projects,
            CollectionKey::Open { project_id } | CollectionKey::Settled { project_id } => {
                Parent::Project(project_id.clone())
            }
        }
    }

    fn of_object(object: &KeptObject) -> Parent {
        match object.kind() {
            ObjectKind::Item => Parent::Thread(object.thread_id().unwrap_or_default().to_owned()),
            ObjectKind::Card => Parent::Project(object.project_id().unwrap_or_default().to_owned()),
            ObjectKind::Project => Parent::Projects,
        }
    }
}

/// An object kept: as the workspace made it; where it holds for, as made or the change it came with where that is
/// later; and where the newest it was said as was made, which an object alike to one kept moves on without taking its
/// place.
#[derive(Clone, Debug)]
pub struct Entry {
    pub object: Arc<KeptObject>,
    pub holds: i64,
    pub at: i64,
}

/// Where an object was said gone: how far that holds, and where it was made. None made before is taken.
#[derive(Clone, Copy, Debug)]
struct Went {
    holds: i64,
    at: i64,
}

#[derive(Default)]
pub struct Synced {
    objects: IndexMap<String, Entry>,
    gone: IndexMap<String, Went>,
    by_parent: HashMap<Parent, IndexSet<String>>,
    /// Each project's coordinator's thread, as its project says it.
    coordinators: IndexMap<String, String>,
}

impl Synced {
    pub fn get(&self, key: &str) -> Option<&Arc<KeptObject>> {
        self.objects.get(key).map(|entry| &entry.object)
    }

    pub fn has(&self, key: &str) -> bool {
        self.objects.contains_key(key)
    }

    /// Where the store last heard of an object, as it holds or as said gone; none where it never did.
    pub fn heard_at(&self, key: &str) -> Option<i64> {
        self.objects
            .get(key)
            .map(|entry| entry.holds)
            .or_else(|| self.gone.get(key).map(|went| went.holds))
    }

    /// Where the newest the workspace said of an object was made; of one said gone, where its going was made.
    pub fn made_at(&self, key: &str) -> Option<i64> {
        self.objects
            .get(key)
            .map(|entry| entry.at)
            .or_else(|| self.gone.get(key).map(|went| went.at))
    }

    /// The keys of a thread's items, a project's cards, or the projects, in the order they were put.
    pub fn under(&self, parent: &Parent) -> Vec<String> {
        self.by_parent
            .get(parent)
            .map(|keys| keys.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// The coordinators' threads of a project, or of every project for none, as the projects kept say them.
    pub fn coordinators_of(&self, project_id: Option<&str>) -> Vec<String> {
        match project_id {
            None => self.coordinators.values().cloned().collect(),
            Some(project_id) => self
                .coordinators
                .get(project_id)
                .cloned()
                .into_iter()
                .collect(),
        }
    }

    /// Every object kept, with where it holds for: what is kept between runs.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.objects.values()
    }

    pub fn entry(&self, key: &str) -> Option<&Entry> {
        self.objects.get(key)
    }

    fn forget(&mut self, key: &str) {
        let Some(entry) = self.objects.shift_remove(key) else {
            return;
        };
        if let Some(keys) = self.by_parent.get_mut(&Parent::of_object(&entry.object)) {
            keys.shift_remove(key);
        }
        if entry.object.kind() == ObjectKind::Project {
            self.coordinators.shift_remove(entry.object.id());
        }
    }

    /// Keeps an object where it is no older than what is kept of it, or of its going: of two alike, the later. It holds
    /// for where it was made, or for the change it came with where that is later (`holds`).
    pub fn put(&mut self, object: &FeedObject, moved: &mut Moved, holds: i64) {
        let key = object.key();
        let kept = self.objects.get(&key);
        if kept.is_some_and(|kept| kept.holds > holds) {
            return;
        }
        let was = self.gone.get(&key).copied();
        let object = match object {
            FeedObject::Gone(gone) => {
                if kept.is_none() && was.is_some_and(|was| was.holds >= holds) {
                    return;
                }
                let went = Went {
                    holds: was.map_or(0, |was| was.holds).max(holds),
                    at: was.map_or(0, |was| was.at).max(gone.at),
                };
                self.gone.insert(key.clone(), went);
                if kept.is_some() {
                    self.forget(&key);
                }
                moved.insert(key);
                return;
            }
            FeedObject::Kept(object) => object,
        };
        if was.is_some_and(|was| was.holds > holds) {
            return;
        }
        // The same as kept: it holds for later, and a screen keeps the one it has.
        if let Some(kept) = kept
            && (Arc::ptr_eq(&kept.object, object) || kept.object.alike(object))
        {
            let entry = Entry {
                object: kept.object.clone(),
                holds: kept.holds.max(holds),
                at: kept.at.max(object.at()),
            };
            self.objects.insert(key, entry);
            return;
        }
        self.gone.shift_remove(&key);
        self.objects.insert(
            key.clone(),
            Entry {
                object: object.clone(),
                holds,
                at: object.at(),
            },
        );
        self.by_parent
            .entry(Parent::of_object(object))
            .or_default()
            .insert(key.clone());
        if object.kind() == ObjectKind::Project {
            match object.coordinator_thread_id() {
                None => {
                    self.coordinators.shift_remove(object.id());
                }
                Some(thread) => {
                    self.coordinators
                        .insert(object.id().to_owned(), thread.to_owned());
                }
            }
        }
        moved.insert(key);
    }

    /// Forgets an object a read no longer had where it was, where it holds for no later than the read. It isn't said
    /// gone: it may have moved to another collection, the change that moved it on its way on the feed.
    pub fn drop_read(&mut self, key: &str, at: i64, moved: &mut Moved) {
        match self.objects.get(key) {
            Some(kept) if kept.holds <= at => {}
            _ => return,
        }
        self.forget(key);
        moved.insert(key.to_owned());
    }

    /// Lets an object go without saying it gone: one a fresh read of its log brings back, wherever that read stood.
    pub fn let_go(&mut self, key: &str, moved: &mut Moved) {
        self.gone.shift_remove(key);
        if !self.objects.contains_key(key) {
            return;
        }
        self.forget(key);
        moved.insert(key.to_owned());
    }

    /// Lets every object of a kind go: what a workspace that works it out anew says differently now.
    pub fn let_kind(&mut self, kind: ObjectKind, moved: &mut Moved) {
        let keys: Vec<String> = self
            .objects
            .iter()
            .filter(|(_, entry)| entry.object.kind() == kind)
            .map(|(key, _)| key.clone())
            .collect();
        for key in keys {
            self.forget(&key);
            moved.insert(key);
        }
        let prefix = format!("{}:", kind.name());
        self.gone.retain(|key, _| !key.starts_with(&prefix));
    }

    /// Forgets what was said gone before `before`: no read older than it can land now, to bring what went back.
    pub fn prune(&mut self, before: i64) {
        self.gone.retain(|_, went| went.holds >= before);
    }

    /// The workspace's order may have gone back (another database's): each object kept holds for nothing in it, so
    /// whatever the workspace says of it next takes its place, and what was said gone is forgotten.
    pub fn forget_order(&mut self) {
        for entry in self.objects.values_mut() {
            entry.holds = 0;
            entry.at = 0;
        }
        self.gone.clear();
    }

    /// How many it keeps as gone.
    pub fn gone_count(&self) -> usize {
        self.gone.len()
    }
}
