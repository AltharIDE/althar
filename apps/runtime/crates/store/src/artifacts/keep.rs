//! Keeping bytes in the artifact store (packages/runtime/src/store/artifacts/artifacts.ts): in files by their SHA-256, and
//! in the record only what they are, how big, and what refers to them, so neither the record nor its backups grow with them,
//! and the same picture twice is kept once. A file is written aside, flushed, and renamed into place before its row is
//! committed, so a row never names a file that isn't there; a file without a row is only space, for a later sweep.

use std::io::Write;
use std::path::Path;

use althar_domain::{ArtifactKind, Sensitivity, kinds};
use althar_record::json::sha256_hex_of;
use althar_record::{Ledger, Writing, set, sql};

use super::{Artifacts, artifact_path};
use crate::acts::ActError;
use crate::reads::first;

/// Where an artifact is referred to from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// A thread's item, as a picture.
    ItemPicture(String),
    /// A thread's item, as a command's output.
    ItemOutput(String),
    /// What the person said, as an image they sent with it.
    InputImage(String),
    /// A canvas's version, as one of its files (ADR-104).
    CanvasFile(String),
    /// A canvas's version, as its manifest.
    CanvasManifest(String),
}

impl Subject {
    /// As a link's columns have it: its type, its id and its role.
    fn columns(&self) -> (&'static str, &str, &'static str) {
        match self {
            Subject::ItemPicture(id) => ("thread_item", id, "image"),
            Subject::ItemOutput(id) => ("thread_item", id, "output"),
            Subject::InputImage(id) => ("user_input", id, "image"),
            Subject::CanvasFile(id) => ("canvas_version", id, "file"),
            Subject::CanvasManifest(id) => ("canvas_version", id, "manifest"),
        }
    }
}

/// What bytes are, and what refers to them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    pub project_id: String,
    pub media_type: String,
    pub kind: ArtifactKind,
    pub sensitivity: Sensitivity,
    pub subject: Subject,
}

/// Bytes in the store, by their digest, with no row yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Put {
    pub sha256: String,
    pub size: usize,
}

/// What is kept: the artifact, by its id and its digest, and how many bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub id: String,
    pub sha256: String,
    pub size: usize,
}

impl Artifacts {
    /// Writes bytes to the store, before any transaction, with no row: [`record`] names them later, inside one. None where
    /// the file couldn't be written.
    pub async fn put(&self, bytes: Vec<u8>) -> Option<Put> {
        let root = self.root.clone();
        let put = tokio::task::spawn_blocking(move || {
            let sha256 = sha256_hex_of(&bytes);
            write(&root, &sha256, &bytes).map(|()| Put {
                sha256,
                size: bytes.len(),
            })
        });
        match put.await {
            Ok(Ok(put)) => Some(put),
            Ok(Err(error)) => {
                tracing::warn!(%error, "Could not write an artifact");
                None
            }
            Err(error) => {
                tracing::warn!(%error, "Could not write an artifact");
                None
            }
        }
    }

    /// Keeps bytes, and that the subject refers to them; none where the file couldn't be written, or its row. Keeping it is
    /// never worth losing the rest of the turn over: the item says it wasn't kept.
    pub async fn keep(&self, ledger: &Ledger, bytes: Vec<u8>, about: About) -> Option<Kept> {
        // The file is in place before any row names it: nothing is written to disk inside the transaction.
        let put = self.put(bytes).await?;
        let recorded = put.clone();
        let id = ledger
            .write::<_, ActError>(None, move |writing| record(writing, &recorded, &about))
            .await;
        match id {
            Ok(id) => Some(Kept {
                id,
                sha256: put.sha256,
                size: put.size,
            }),
            Err(error) => {
                tracing::warn!(%error, "Could not keep an artifact");
                None
            }
        }
    }
}

/// Writes the bytes to their file, unless it is there already: aside first, flushed, then renamed into place. One a failed
/// write left aside goes with it.
fn write(root: &Path, sha256: &str, bytes: &[u8]) -> std::io::Result<()> {
    let target = artifact_path(root, sha256);
    let there = std::fs::metadata(&target);
    if there.is_ok_and(|there| there.len() == bytes.len() as u64) {
        return Ok(());
    }
    let incoming = root.join(".incoming");
    std::fs::create_dir_all(&incoming)?;
    let mut aside = tempfile::NamedTempFile::new_in(&incoming)?;
    aside.write_all(bytes)?;
    aside.as_file().sync_all()?;
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)?;
    }
    aside.persist(&target).map_err(|failed| failed.error)?;
    Ok(())
}

/// Records bytes put before, and that the subject refers to them, in the caller's transaction; the artifact's id. The same
/// bytes in the same project are one artifact, referred to again.
pub fn record(writing: &Writing<'_>, put: &Put, about: &About) -> Result<String, ActError> {
    let at = writing.timestamp()?;
    let known: Option<String> = writing.read(|connection| {
        first(
            connection,
            "SELECT id FROM artifacts WHERE project_id = ?1 AND sha256 = ?2 LIMIT 1",
            (&about.project_id, &put.sha256),
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    let id = match known {
        Some(id) => id,
        None => {
            let id = writing.id::<kinds::Artifact>()?;
            writing.insert(&set!("artifacts";
                "id" => id.clone(),
                "project_id" => about.project_id.clone(),
                "sha256" => put.sha256.clone(),
                "size" => put.size as i64,
                "media_type" => about.media_type.clone(),
                "kind" => about.kind.as_str().to_owned(),
                "sensitivity" => about.sensitivity.as_str().to_owned(),
                "created_at" => at.clone(),
            ))?;
            id
        }
    };
    let (subject_type, subject_id, role) = about.subject.columns();
    writing.run(
        sql!(
            "INSERT OR IGNORE INTO artifact_links (project_id, artifact_id, subject_type, subject_id, role, created_at)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
        ),
        (&about.project_id, &id, subject_type, subject_id, role, at),
    )?;
    Ok(id)
}
