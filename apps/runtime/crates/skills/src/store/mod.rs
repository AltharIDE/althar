//! The shared store, in Althar's per-user data and never in a project checkout:
//!
//! ```text
//! objects/<tree-hash>/   immutable skill trees, read-only, files and folders
//! installs.json          what is installed: source, pin, hashes, review state
//! runs/<run-id>/<agent>/ one run's projection (`runs`)
//! ```

mod installs;
mod legacy;
pub(crate) mod trees;

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::Value;

use crate::errors::{StoreFailed, doing};
use crate::skill::{Files, is_safe_path};
use trees::{exists, lock_tree, read_tree, remove_tree};

pub use installs::{Install, Listed, Past, Review, Source};
pub(crate) use installs::{in_order, version_of};

/// Whether a text is a tree's hash.
pub fn is_tree_hash(text: &str) -> bool {
    is_hex(text, 64)
}

pub(crate) fn is_hex(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A name of its own for a file while it is written.
fn some_name() -> Result<String, StoreFailed> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)
        .map_err(|error| StoreFailed(format!("reading the system's random bytes: {error}")))?;
    Ok(crate::skill::hex(&bytes))
}

/// Moves a staged tree where it is kept, a damaged one there moved aside first, and removed once it is replaced.
fn take_the_place(staging: &Path, object: &Path, hash: &str) -> Result<(), StoreFailed> {
    let storing = || doing(format!("storing {hash}"));
    if !exists(object) {
        return std::fs::rename(staging, object).map_err(storing());
    }
    let aside = object.with_file_name(format!("{hash}.{}.damaged", some_name()?));
    std::fs::rename(object, &aside).map_err(storing())?;
    if let Err(error) = std::fs::rename(staging, object) {
        // Left as it was: the failure says enough.
        let _ = std::fs::rename(&aside, object);
        return Err(storing()(error));
    }
    remove_tree(&aside)
}

/// The person's store of skills. Its copies are the same store: a change to what is installed waits for the one before it.
#[derive(Clone, Debug)]
pub struct SkillStore {
    root: PathBuf,
    changing: Arc<Mutex<()>>,
    /// The runs whose copies this Althar laid out (`runs`).
    pub(crate) laid: Arc<Mutex<BTreeSet<String>>>,
}

impl SkillStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            changing: Arc::default(),
            laid: Arc::default(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Held while installs.json is read, changed and written again: two at once would lose one.
    pub(crate) fn changing(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn object(&self, hash: &str) -> Result<PathBuf, StoreFailed> {
        if !is_tree_hash(hash) {
            let why = "a tree hash is 64 lowercase hex characters";
            return Err(StoreFailed(why.to_owned()));
        }
        Ok(self.root.join("objects").join(hash))
    }

    /// Whether the store holds a version under this hash, as a reviewed card names it.
    pub fn has(&self, hash: &str) -> Result<bool, StoreFailed> {
        self.object(hash).map(|object| exists(&object))
    }

    /// Keeps a skill tree under its hash. The same tree is the same object, so putting it twice changes nothing. Refuses an
    /// unsafe path rather than writing outside the object. Its files and folders are read-only once in place. One there that
    /// is damaged is put right.
    pub fn put(&self, files: &Files) -> Result<String, StoreFailed> {
        for (path, _) in files.iter() {
            if !is_safe_path(path) {
                return Err(StoreFailed(format!("unsafe path in skill: {path}")));
            }
        }
        let hash = files.tree_hash();
        let object = self.object(&hash)?;
        if exists(&object) && self.read(&hash).is_ok() {
            return Ok(hash);
        }
        let staging = object.with_file_name(format!("{hash}.{}.partial", some_name()?));
        let staged = std::fs::create_dir_all(&staging)
            .and_then(|()| {
                files
                    .iter()
                    .try_for_each(|(path, bytes)| trees::write_file(&staging, path, bytes, false))
            })
            .map_err(doing(format_args!("staging {hash}")))
            // Locked before it is renamed into place, so no reader ever sees a writable object; within one folder, a rename
            // needs no write on the folder moved.
            .and_then(|()| lock_tree(&staging))
            .and_then(|()| take_the_place(&staging, &object, &hash));
        if let Err(error) = staged {
            remove_tree(&staging)?;
            // Another writer put the same tree there first: it is the same object.
            if self.read(&hash).is_err() {
                return Err(error);
            }
        }
        Ok(hash)
    }

    /// Reads a stored tree back, and checks it still hashes to its name. A symlink or a changed file is a refusal.
    pub fn read(&self, hash: &str) -> Result<Files, StoreFailed> {
        let files = read_tree(&self.object(hash)?, hash)?;
        if files.tree_hash() != hash {
            let why = format!("the stored skill {hash} no longer matches its hash");
            return Err(StoreFailed(why));
        }
        Ok(files)
    }

    fn installs_file(&self) -> PathBuf {
        self.root.join("installs.json")
    }

    /// What installs.json holds, without what an older Althar shipped; none where there is no file yet. Any other failure is
    /// said, so an unreadable record is never taken for empty.
    fn installs_kept(&self) -> Result<Option<Vec<Value>>, StoreFailed> {
        let text = match std::fs::read(self.installs_file()) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(doing("reading installs.json")(error)),
        };
        let parsed: Value = serde_json::from_str(&text)
            .map_err(|_| StoreFailed("installs.json is not JSON".to_owned()))?;
        installs::listed_in(legacy::without_bundled(parsed)).map(Some)
    }

    /// What is installed. Refused whole where any of it doesn't read, so a change is never written over a record it couldn't
    /// read.
    pub fn installs(&self) -> Result<Vec<Install>, StoreFailed> {
        let kept = self.installs_kept()?.unwrap_or_default();
        let read = |one: Value| {
            Install::read(one)
                .map_err(|why| StoreFailed(format!("installs.json does not read: {why}")))
        };
        kept.into_iter().map(read).collect()
    }

    /// What is installed, for reading only (a list, a run's selection): an install that doesn't read is kept to itself,
    /// named by its id where it has one, and the rest are read as they are. Only a file that isn't an install list at all
    /// fails.
    pub fn listed(&self) -> Result<Vec<Listed>, StoreFailed> {
        let kept = self.installs_kept()?.unwrap_or_default();
        let read = |(at, one): (usize, Value)| {
            let named = one.get("id").and_then(Value::as_str);
            let named = named.filter(|id| !id.is_empty()).map(str::to_owned);
            match Install::read(one) {
                Ok(install) => Listed::Install(install),
                Err(problem) => Listed::Broken {
                    id: named.unwrap_or_else(|| format!("#{}", at + 1)),
                    problem,
                    at,
                },
            }
        };
        Ok(kept.into_iter().enumerate().map(read).collect())
    }

    /// Writes what is installed, so a reader sees the old file or the new one, never half.
    pub(crate) fn write(&self, installs: &[Install]) -> Result<(), StoreFailed> {
        let text = installs::written(installs)?;
        let path = self.installs_file();
        let next = path.with_extension(format!("json.{}.tmp", some_name()?));
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(&self.root)?;
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(&next)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&next, &path)
        };
        write().map_err(|error| {
            let _ = std::fs::remove_file(&next);
            doing(format_args!("writing {}", path.display()))(error)
        })
    }
}
