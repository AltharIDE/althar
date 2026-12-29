//! The artifact store (packages/runtime/src/store/artifacts): bytes kept by their SHA-256 in files under the profile, which
//! the record names ([`keep`]), and what an agent hands back beside its words as an item keeps it: pictures and files
//! ([`handed`]), a command's output ([`output`]) and what a failed one printed, in short ([`diagnostics`]).

pub mod diagnostics;
pub mod handed;
mod keep;
pub mod output;
pub mod pictures;

pub use keep::{About, Kept, Put, Subject, record};
pub use pictures::{picture_size, picture_type};

use std::path::{Path, PathBuf};

/// Where the bytes are.
#[derive(Clone, Debug)]
pub struct Artifacts {
    root: PathBuf,
}

impl Artifacts {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// The bytes kept under a digest, or none where they aren't, can't be read or the name is no digest's. It waits on
    /// the disk: off the threads that answer, and never while it holds a reader ([`crate::Cpu`]).
    pub fn read(&self, sha256: &str) -> Option<Vec<u8>> {
        if !is_digest(sha256) {
            return None;
        }
        std::fs::read(artifact_path(&self.root, sha256)).ok()
    }

    /// The folder they are in, and the file in it a digest is kept in: none where the name is no digest's.
    pub fn file(&self, sha256: &str) -> Option<(&Path, PathBuf)> {
        is_digest(sha256).then(|| (self.root.as_path(), artifact_path(&self.root, sha256)))
    }

    /// The bytes kept under a digest, as text ([`text_of`]).
    pub fn text(&self, sha256: &str) -> Option<String> {
        self.read(sha256).map(text_of)
    }
}

/// The file a digest is kept in: two levels, so no folder holds too many.
fn artifact_path(root: &Path, sha256: &str) -> PathBuf {
    root.join(&sha256[..2]).join(sha256)
}

/// A digest as the store names files: 64 hex digits, in lowercase, and nothing else.
fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Bytes as `new TextDecoder().decode` reads them: UTF-8 without the mark some files begin with, and each part that is
/// none as U+FFFD.
pub fn text_of(bytes: Vec<u8>) -> String {
    let marked = bytes.starts_with(b"\xEF\xBB\xBF");
    if marked {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_is_kept_under_a_digest_and_nothing_else() {
        let folder = tempfile::tempdir().unwrap();
        let digest = "ab".repeat(32);
        std::fs::create_dir(folder.path().join("ab")).unwrap();
        std::fs::write(folder.path().join("ab").join(&digest), "kept").unwrap();
        std::fs::write(folder.path().join("beside"), "not an artifact").unwrap();
        let artifacts = Artifacts::new(folder.path().to_owned());
        assert_eq!(artifacts.text(&digest).as_deref(), Some("kept"));
        for other in [
            "cd".repeat(32),
            digest.to_uppercase(),
            "../beside".to_owned(),
            String::new(),
            "é".repeat(32),
        ] {
            assert_eq!(artifacts.read(&other), None, "{other}");
        }
    }

    /// The answers are `new TextDecoder().decode`'s, of Node 22.
    #[test]
    fn reads_bytes_as_a_text_decoder_does() {
        for (bytes, text) in [
            (&b"plain"[..], "plain"),
            (b"\xEF\xBB\xBFmarked", "marked"),
            (b"\xEF\xBB\xBF\xEF\xBB\xBFtwice", "\u{FEFF}twice"),
            (b"\xEF\xBB\xBF\xFFx", "\u{FFFD}x"),
            (b"a\xE2\x82z", "a\u{FFFD}z"),
            (b"a\xF0\x9F\x98", "a\u{FFFD}"),
            (b"\xED\xA0\x80", "\u{FFFD}\u{FFFD}\u{FFFD}"),
            (b"\xC0\xAF", "\u{FFFD}\u{FFFD}"),
        ] {
            assert_eq!(text_of(bytes.to_vec()), text, "{bytes:?}");
        }
    }
}
