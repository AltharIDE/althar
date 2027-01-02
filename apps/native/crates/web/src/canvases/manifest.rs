//! A version's manifest, as the artifact store keeps it: `CANVAS_LIMITS`, `canvasKindOf` and `CanvasManifest` of
//! `packages/contracts/src/canvases/canvases.ts`, `artifactPath` and `isDigest` of `packages/runtime/src/kit/files/
//! artifactFiles.ts`, and `manifestAt` and `fileIn` of `main/canvases/serve.ts`. `manifest_at` reads with `std::fs`,
//! blocking, and keeps the manifests it has read by digest as `serve.ts` does.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::address::BOARDS_ENTRY;

/// What one version may hold.
pub struct CanvasLimits {
    pub files: u32,
    /// Bytes in all of a version's files.
    pub bytes: u64,
    /// Bytes in one file.
    pub file: u64,
    /// Bytes of a Markdown, Mermaid or SVG entry the window reads to draw.
    pub text: u64,
    /// A name's and a group's characters.
    pub name: usize,
    /// A title's characters.
    pub title: usize,
    /// A note's characters, and a comment's.
    pub note: usize,
}

pub const CANVAS_LIMITS: CanvasLimits = CanvasLimits {
    files: 2000,
    bytes: 100 * 1024 * 1024,
    file: 50 * 1024 * 1024,
    text: 2 * 1024 * 1024,
    name: 60,
    title: 120,
    note: 2000,
};

/// How a canvas is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasKind {
    Markdown,
    Mermaid,
    Svg,
    Picture,
    Html,
    Boards,
}

/// The files the window shows as what they are, in its own viewer: a PDF, a workbook, a film.
const FILES: &[&str] = &[
    "pdf", "docx", "xlsx", "pptx", "ipynb", "csv", "tsv", "avif", "bmp", "ico", "heic", "heif",
    "mp4", "m4v", "mov", "webm", "mp3", "m4a", "wav", "ogg", "flac",
];

/// `/\.([a-z0-9]+)$/` of the lowercased path, or none.
fn extension_of(path: &str) -> String {
    let lower = path.to_lowercase();
    let tail = lower.rsplit_once('.').map(|(_, tail)| tail);
    match tail {
        Some(tail)
            if !tail.is_empty()
                && tail
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) =>
        {
            tail.to_string()
        }
        _ => String::new(),
    }
}

/// Whether a canvas's entry is a file the window shows in its own viewer, rather than a picture it draws.
pub fn is_file_entry(path: &str) -> bool {
    FILES.contains(&extension_of(path).as_str())
}

/// How a canvas whose entry is at `path` is drawn; `None` for an entry Althar can't draw.
pub fn canvas_kind_of(path: &str) -> Option<CanvasKind> {
    if path == BOARDS_ENTRY {
        return Some(CanvasKind::Boards);
    }
    match extension_of(path).as_str() {
        "md" | "markdown" => Some(CanvasKind::Markdown),
        "mmd" | "mermaid" => Some(CanvasKind::Mermaid),
        "svg" => Some(CanvasKind::Svg),
        "png" | "jpg" | "jpeg" | "gif" | "webp" => Some(CanvasKind::Picture),
        "html" | "htm" => Some(CanvasKind::Html),
        _ => is_file_entry(path).then_some(CanvasKind::Picture),
    }
}

/// A file of a version: its path inside the canvas (with `/`), its digest in the artifact store, its size and its type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasFile {
    pub path: String,
    pub sha256: String,
    pub size: serde_json::Number,
    #[serde(rename = "type")]
    pub kind: String,
}

impl CanvasFile {
    pub fn new(path: &str, sha256: &str, size: u64, kind: &str) -> Self {
        CanvasFile {
            path: path.into(),
            sha256: sha256.into(),
            size: size.into(),
            kind: kind.into(),
        }
    }

    /// The size as a JS number reads it.
    pub fn size_f64(&self) -> f64 {
        self.size.as_f64().unwrap_or(f64::NAN)
    }
}

/// A version's manifest: the file drawn first, and every file, by path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasManifest {
    pub entry: String,
    pub files: Vec<CanvasFile>,
}

/// Whether a value is a digest: 64 lowercase hex characters.
pub fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Where the artifact store at `root` keeps a digest's bytes. The digest must be one (`is_digest`).
pub fn artifact_path(root: &Path, sha256: &str) -> PathBuf {
    root.join(&sha256[..2]).join(sha256)
}

/// The manifests read so far, by digest: a digest's bytes never change.
static MANIFESTS: LazyLock<Mutex<HashMap<String, CanvasManifest>>> = LazyLock::new(Mutex::default);

/// The manifest at a digest, read from the artifact store and checked against its digest; `None` for anything else.
pub fn manifest_at(root: &Path, digest: &str) -> Option<CanvasManifest> {
    if !is_digest(digest) {
        return None;
    }
    if let Some(known) = MANIFESTS.lock().ok()?.get(digest) {
        return Some(known.clone());
    }
    let bytes = std::fs::read(artifact_path(root, digest)).ok()?;
    if hex(&Sha256::digest(&bytes)) != digest {
        return None;
    }
    let manifest: CanvasManifest = serde_json::from_slice(&bytes).ok()?;
    MANIFESTS
        .lock()
        .ok()?
        .insert(digest.to_string(), manifest.clone());
    Some(manifest)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The file an address's path names in a manifest: the entry for the version's root, a folder's index, else the path itself.
pub fn file_in<'a>(manifest: &'a CanvasManifest, path: &str) -> Option<&'a CanvasFile> {
    let files = &manifest.files;
    if path.is_empty() {
        return files.iter().find(|file| file.path == manifest.entry);
    }
    if let Some(exact) = files.iter().find(|file| file.path == path) {
        return Some(exact);
    }
    let index = if path.ends_with('/') {
        format!("{path}index.html")
    } else {
        format!("{path}/index.html")
    };
    files.iter().find(|file| file.path == index)
}

/// The manifest's bytes: its files in path order, so the same files are always the same digest (`manifestBytes`).
pub fn manifest_bytes(manifest: &CanvasManifest) -> Vec<u8> {
    let mut files = manifest.files.clone();
    // JS compares strings by UTF-16 code units.
    files.sort_by(|a, b| a.path.encode_utf16().cmp(b.path.encode_utf16()));
    serde_json::to_vec(&CanvasManifest {
        entry: manifest.entry.clone(),
        files,
    })
    .unwrap_or_default()
}

/// Forgets the manifests read: for tests.
pub fn forget_manifests() {
    if let Ok(mut known) = MANIFESTS.lock() {
        known.clear();
    }
}
