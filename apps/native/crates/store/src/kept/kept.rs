//! Where a client keeps the store between runs, so it opens on what it last showed and the feed goes on from where it
//! stood, rather than reading everything again (docs/plans/sync.md, 2.2). Each client keeps it its own way: the desktop
//! on disk, the phone in its own storage. What it keeps is the store's to say: it is given what changed since it last
//! wrote (`KeptChanges`), each object by its key and each collection by its name, and gives back all of it as it stands
//! (`KeptState`). A write that is whole takes the place of everything kept. Tests keep it in memory.

use std::fmt;

use futures_lite::future::BoxedLocal;

use crate::store::{KeptChanges, KeptState};

/// Why what is kept couldn't be read or written: the storage's own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptError(pub String);

impl fmt::Display for KeptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for KeptError {}

pub trait Kept {
    /// What was kept, for the workspace it is of; none where nothing was, or it was of another workspace.
    fn read(&self) -> BoxedLocal<Result<Option<KeptState>, KeptError>>;
    /// What changed since the last write: put each object and collection, let each gone go, and keep where it stands.
    fn write(&self, changes: KeptChanges) -> BoxedLocal<Result<(), KeptError>>;
    fn clear(&self) -> BoxedLocal<Result<(), KeptError>>;
}
