//! A new profile's store, made once a program: each migration is run from nothing once, and every other test starts from a copy
//! of what came of it, as a store closed leaves it. What a migration does is held by the tests of `crates/record`.

use std::path::Path;
use std::sync::OnceLock;

use althar_record::{Options, Store};

/// Opens a store where there is a folder for it: a new one, unless one is there already.
pub fn open(filename: &Path) -> Store {
    static NEW: OnceLock<Vec<u8>> = OnceLock::new();
    if !filename.exists() {
        let new = NEW.get_or_init(|| {
            let folder = tempfile::tempdir().unwrap();
            let made = folder.path().join("new.sqlite");
            drop(Store::open(Options::file(&made)).unwrap());
            // All of it is in the one file once it is closed.
            let beside = made.with_extension("sqlite-wal");
            assert!(std::fs::metadata(beside).map_or(0, |found| found.len()) == 0);
            std::fs::read(made).unwrap()
        });
        std::fs::write(filename, new).unwrap();
    }
    Store::open(Options::file(filename)).unwrap()
}
