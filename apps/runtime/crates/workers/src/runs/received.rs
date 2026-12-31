//! What a worker sends back, kept in private files as it arrives (packages/worker-protocol/src/agentRuns/agentReceived.ts): a
//! checkpoint's patch or commits can be large, so none is ever held whole in memory. Refused at once, in words to show, where the
//! workspace's disk hasn't room for it.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ring::digest::{Context, SHA256};
use tempfile::TempDir;
use tokio::fs::File;
use tokio::io::AsyncWriteExt;

use crate::runs::checkout::size_words;

/// What stays free on the workspace's disk however large a checkpoint is: the workspace keeps working while one arrives.
const KEPT_FREE: u64 = 256 * 1024 * 1024;

/// A part of a worker's checkpoint, whole: in a private file, gone once nothing holds it any more; an empty one in none.
#[derive(Clone, Debug, Default)]
pub struct Part {
    kept: Option<(Arc<TempDir>, PathBuf)>,
    pub size: u64,
}

impl Part {
    /// One made here, as a test's: its bytes in a file of its own.
    pub fn holding(bytes: &[u8]) -> io::Result<Self> {
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        let folder = Arc::new(tempfile::tempdir()?);
        let path = folder.path().join("part");
        std::fs::write(&path, bytes)?;
        Ok(Self {
            kept: Some((folder, path)),
            size: bytes.len() as u64,
        })
    }

    /// Where it is; none for an empty one.
    pub fn path(&self) -> Option<&Path> {
        self.kept.as_ref().map(|(_, path)| path.as_path())
    }

    /// Its bytes, read whole: for what is known to be small.
    pub fn read(&self) -> io::Result<Vec<u8>> {
        self.path().map_or_else(|| Ok(Vec::new()), std::fs::read)
    }
}

struct Arriving {
    size: u64,
    sha256: Vec<u8>,
    written: u64,
    hash: Context,
    file: Option<(PathBuf, File)>,
}

/// Parts of a checkpoint as they arrive.
pub(crate) struct Parts {
    folder: Option<Arc<TempDir>>,
    parts: Vec<Arriving>,
    failed: bool,
}

/// Why what a worker sent isn't kept.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unkept {
    /// The workspace has no room for it, or couldn't write it: in words to show. The changes stay on the worker.
    Here(String),
    /// It isn't what the worker said it would be.
    Damaged,
}

impl Parts {
    /// Ready to take each of a size and digest.
    pub(crate) async fn new(parts: &[(u32, &[u8])]) -> Result<Self, Unkept> {
        let total: u64 = parts.iter().map(|(size, _)| u64::from(*size)).sum();
        let unwritten = |_| Unkept::Here(UNWRITTEN.to_owned());
        let folder = match total {
            0 => None,
            _ => {
                let made = tokio::task::spawn_blocking(move || made(total)).await;
                Some(made.map_err(|_| Unkept::Here(UNWRITTEN.to_owned()))??)
            }
        };
        let mut arriving = Vec::new();
        for (at, (size, sha256)) in parts.iter().enumerate() {
            let file = match &folder {
                Some(folder) if *size > 0 => {
                    let path = folder.path().join(format!("part-{at}"));
                    let made = File::create_new(&path).await.map_err(unwritten)?;
                    Some((path, made))
                }
                _ => None,
            };
            arriving.push(Arriving {
                size: u64::from(*size),
                sha256: sha256.to_vec(),
                written: 0,
                hash: Context::new(&SHA256),
                file,
            });
        }
        Ok(Self {
            folder,
            parts: arriving,
            failed: false,
        })
    }

    /// Takes the next bytes of a part, once its disk has room for more: false where they don't fit it.
    pub(crate) async fn write(&mut self, at: usize, data: &[u8]) -> bool {
        let Some(part) = self.parts.get_mut(at) else {
            return false;
        };
        let (Some((_, file)), true) = (&mut part.file, !data.is_empty()) else {
            return false;
        };
        let written = part.written + data.len() as u64;
        if written > part.size {
            return false;
        }
        part.written = written;
        part.hash.update(data);
        // Said as they are all here: what comes meanwhile is let go.
        self.failed |= file.write_all(data).await.is_err();
        true
    }

    /// Whether all of each has arrived.
    pub(crate) fn is_complete(&self) -> bool {
        self.parts.iter().all(|part| part.written == part.size)
    }

    /// Every part, checked against the digest the worker gave.
    pub(crate) async fn finish(self) -> Result<Vec<Part>, Unkept> {
        let mut whole = Vec::new();
        let mut failed = self.failed;
        for part in self.parts {
            let mut kept = None;
            if let (Some((path, mut file)), Some(folder)) = (part.file, &self.folder) {
                failed |= file.flush().await.is_err();
                kept = Some((folder.clone(), path));
            }
            if failed {
                return Err(Unkept::Here(UNWRITTEN.to_owned()));
            }
            if part.hash.finish().as_ref() != part.sha256 {
                return Err(Unkept::Damaged);
            }
            whole.push(Part {
                kept,
                size: part.size,
            });
        }
        Ok(whole)
    }
}

const UNWRITTEN: &str = "The workspace couldn’t write the worker’s changes to its disk.";

fn made(total: u64) -> Result<Arc<TempDir>, Unkept> {
    let folder = tempfile::Builder::new()
        .prefix("althar-worker-checkpoint-")
        .tempdir();
    let folder = folder.map_err(|_| Unkept::Here(UNWRITTEN.to_owned()))?;
    let free = althar_kit::files::disk_of(folder.path()).map(|disk| disk.free);
    match free {
        Some(free) if total + KEPT_FREE > free => Err(Unkept::Here(format!(
            "This computer has {} free; the worker’s changes need {} here. Free space on this computer, then try again: the changes stay on the worker meanwhile.",
            size_words(free),
            size_words(total)
        ))),
        _ => Ok(Arc::new(folder)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(bytes: &[u8]) -> Vec<u8> {
        ring::digest::digest(&SHA256, bytes).as_ref().to_vec()
    }

    #[tokio::test]
    async fn each_part_is_kept_whole_until_let_go_and_only_as_it_was_said_to_be() {
        let (patch, none) = (sha(b"a patch"), sha(b""));
        let mut parts = Parts::new(&[(7, &patch), (0, &none)]).await.unwrap();
        assert!(parts.write(0, b"a pa").await && !parts.is_complete());
        assert!(!parts.write(0, b"tches").await && !parts.write(1, b"a").await);
        assert!(!parts.write(0, b"").await && !parts.write(2, b"a").await);
        assert!(parts.write(0, b"tch").await && parts.is_complete());
        let whole = parts.finish().await.unwrap();
        assert_eq!(whole[0].read().unwrap(), b"a patch");
        assert_eq!((whole[1].path(), whole[1].size), (None, 0));
        let path = whole[0].path().unwrap().to_owned();
        assert!(path.exists());
        drop(whole);
        assert!(!path.exists());
        let mut parts = Parts::new(&[(1, &patch)]).await.unwrap();
        assert!(parts.write(0, b"a").await);
        assert!(matches!(parts.finish().await, Err(Unkept::Damaged)));
    }
}
