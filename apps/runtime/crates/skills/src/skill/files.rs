//! A skill's files, and the hashes that name them.

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::sync::LazyLock;

use althar_kit::js::{Pattern, by_units};
use sha2::{Digest, Sha256};

/// A skill's files by relative path (forward slashes), in the order they were read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files(Vec<(String, Vec<u8>)>);

impl Files {
    /// Keeps a file, in place of one already at its path.
    pub fn set(&mut self, path: impl Into<String>, bytes: Vec<u8>) {
        let path = path.into();
        match self.0.iter_mut().find(|(there, _)| *there == path) {
            Some((_, kept)) => *kept = bytes,
            None => self.0.push((path, bytes)),
        }
    }

    pub fn get(&self, path: &str) -> Option<&[u8]> {
        let found = self.0.iter().find(|(there, _)| there == path);
        found.map(|(_, bytes)| bytes.as_slice())
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.0
            .iter()
            .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
    }

    /// Them in path order, as git and the tree hash sort them: by code unit, not by a language's order.
    pub fn by_path(&self) -> Vec<(&str, &[u8])> {
        let mut files: Vec<_> = self.iter().collect();
        files.sort_by(|(a, _), (b, _)| by_units(a, b));
        files
    }

    /// Each file's hash, in path order.
    pub fn hashes(&self) -> Vec<(&str, String)> {
        let hashed = |(path, bytes)| (path, sha256(bytes));
        self.by_path().into_iter().map(hashed).collect()
    }

    /// One hash for the whole tree: the same files give the same hash whatever order they were read in.
    pub fn tree_hash(&self) -> String {
        let mut hashes = self.hashes();
        // The TypeScript goes through an object's keys, whose whole numbers come first.
        hashes.sort_by(|(a, _), (b, _)| match (place(a), place(b)) {
            (Some(a), Some(b)) => a.cmp(&b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        });
        let mut hash = Sha256::new();
        for (path, digest) in hashes {
            hash.update(format!("{path}\0{digest}\n"));
        }
        hex(&hash.finalize())
    }
}

impl<P: Into<String>> FromIterator<(P, Vec<u8>)> for Files {
    fn from_iter<T: IntoIterator<Item = (P, Vec<u8>)>>(files: T) -> Self {
        let mut kept = Self::default();
        for (path, bytes) in files {
            kept.set(path, bytes);
        }
        kept
    }
}

/// The whole number a key is, where JavaScript keeps it as an object's place.
pub(super) fn place(key: &str) -> Option<u32> {
    let at: u32 = key.parse().ok()?;
    (at != u32::MAX && at.to_string() == key).then_some(at)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

pub fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// A file an agent could run: a script by its extension, or anything under a `scripts/` folder. Althar never runs one.
pub fn looks_executable(path: &str) -> bool {
    static SCRIPT: LazyLock<Pattern> =
        LazyLock::new(|| Pattern::new(r"\.(sh|bash|zsh|js|cjs|mjs|ts|py|rb|pl|ps1|bat|cmd)$"));
    static SCRIPTS: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"(^|\/)scripts\/"));
    SCRIPT.test(path) || SCRIPTS.test(path)
}
