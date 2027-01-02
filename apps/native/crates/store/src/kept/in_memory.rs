//! The store kept in memory, for as long as it lives: the same across stores made from it, as a client's storage is
//! across runs, so a client that connects again opens on what it showed and goes on from where it stood. Each write puts
//! what changed in its place, by key and by name; the objects are the workspace's, which nothing changes, so they are
//! kept as given.

use std::sync::{Arc, Mutex};

use futures_lite::future::{self, BoxedLocal, FutureExt};
use indexmap::IndexMap;

use super::kept::{Kept, KeptError};
use crate::store::{KeptChanges, KeptCollection, KeptEntry, KeptState, Projections};
use crate::wire::FeedPositions;

#[derive(Default)]
struct Memory {
    standing: Option<(Option<FeedPositions>, i64, Projections)>,
    objects: IndexMap<String, KeptEntry>,
    collections: IndexMap<String, KeptCollection>,
}

/// The store kept in memory; clones keep the same.
#[derive(Clone, Default)]
pub struct KeptInMemory {
    memory: Arc<Mutex<Memory>>,
}

impl KeptInMemory {
    pub fn new() -> KeptInMemory {
        KeptInMemory::default()
    }

    fn with<A>(&self, f: impl FnOnce(&mut Memory) -> A) -> A {
        f(&mut self
            .memory
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    /// What it keeps now.
    pub fn state(&self) -> Option<KeptState> {
        self.with(|memory| {
            let (positions, cursor, projections) = memory.standing.clone()?;
            Some(KeptState {
                positions,
                cursor,
                projections,
                objects: memory.objects.values().cloned().collect(),
                collections: memory.collections.values().cloned().collect(),
            })
        })
    }

    /// Takes in what changed.
    pub fn put(&self, changes: KeptChanges) {
        self.with(|memory| {
            if changes.whole {
                memory.objects.clear();
                memory.collections.clear();
            }
            for key in &changes.objects_gone {
                memory.objects.shift_remove(key);
            }
            for entry in changes.objects {
                memory.objects.insert(entry.object.key(), entry);
            }
            for name in &changes.collections_gone {
                memory.collections.shift_remove(name);
            }
            for one in changes.collections {
                memory.collections.insert(one.key.name(), one);
            }
            memory.standing = Some((changes.positions, changes.cursor, changes.projections));
        });
    }

    pub fn forget(&self) {
        self.with(|memory| *memory = Memory::default());
    }
}

impl Kept for KeptInMemory {
    fn read(&self) -> BoxedLocal<Result<Option<KeptState>, KeptError>> {
        future::ready(Ok(self.state())).boxed_local()
    }

    fn write(&self, changes: KeptChanges) -> BoxedLocal<Result<(), KeptError>> {
        self.put(changes);
        future::ready(Ok(())).boxed_local()
    }

    fn clear(&self) -> BoxedLocal<Result<(), KeptError>> {
        self.forget();
        future::ready(Ok(())).boxed_local()
    }
}
