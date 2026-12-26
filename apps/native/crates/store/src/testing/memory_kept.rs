//! The store kept in memory (kept/in_memory.rs), as a test reads it: how many writes it took, and a write that fails as
//! a client's storage that is full.

use std::cell::Cell;
use std::rc::Rc;

use futures_lite::future::{self, BoxedLocal, FutureExt};

use crate::kept::{Kept, KeptError, KeptInMemory};
use crate::store::{KeptChanges, KeptState};

#[derive(Clone, Default)]
pub struct MemoryKept {
    kept: KeptInMemory,
    writes: Rc<Cell<usize>>,
    failing: Rc<Cell<bool>>,
}

impl MemoryKept {
    pub fn new() -> MemoryKept {
        MemoryKept::default()
    }

    /// How many writes it took.
    pub fn writes(&self) -> usize {
        self.writes.get()
    }

    /// The next write fails, as a client's storage that is full.
    pub fn fail_next(&self) {
        self.failing.set(true);
    }

    /// What it keeps now.
    pub fn state(&self) -> Option<KeptState> {
        self.kept.state()
    }
}

impl Kept for MemoryKept {
    fn read(&self) -> BoxedLocal<Result<Option<KeptState>, KeptError>> {
        self.kept.read()
    }

    fn write(&self, changes: KeptChanges) -> BoxedLocal<Result<(), KeptError>> {
        if self.failing.replace(false) {
            return future::ready(Err(KeptError("storage full".into()))).boxed_local();
        }
        self.writes.set(self.writes.get() + 1);
        self.kept.write(changes)
    }

    fn clear(&self) -> BoxedLocal<Result<(), KeptError>> {
        self.kept.clear()
    }
}
