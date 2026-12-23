//! Which files the window shows as what they are, and where its viewer reads one from (the renderer's
//! `shared/files/shown.ts`): wherever one opens, in a thread, beside its code, in the Changes view or as an artifact, it
//! is asked here.

use althar_contract::CanvasKind;

use super::address::{FileAsked, canvas_file_url, file_url};
use crate::shared::words::{Platform, platform};

/// What a file shows as.
// kit: files/FileFormat once ported
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFormat {
    Pdf,
    Word,
    Sheet,
    Slides,
    Notebook,
    Table,
    Picture,
    /// A phone's photo, which no browser draws: shown where the system can make a JPEG of it.
    Photo,
    Video,
    Audio,
}

/// The extension of a path, lowercased, as `/\.([a-z0-9]+)$/i` reads it.
fn extension_of(path: &str) -> Option<String> {
    let tail = path.rsplit_once('.')?.1;
    (!tail.is_empty() && tail.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        .then(|| tail.to_ascii_lowercase())
}

/// What a file shows as, or none where Althar doesn't show it: it opens in an app of its own.
// kit: files/formatOf once ported
pub fn format_of(path: &str) -> Option<FileFormat> {
    Some(match extension_of(path)?.as_str() {
        "pdf" => FileFormat::Pdf,
        "docx" => FileFormat::Word,
        "xlsx" => FileFormat::Sheet,
        "pptx" => FileFormat::Slides,
        "ipynb" => FileFormat::Notebook,
        "csv" | "tsv" => FileFormat::Table,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "avif" | "bmp" | "ico" => {
            FileFormat::Picture
        }
        "heic" | "heif" => FileFormat::Photo,
        "mp4" | "m4v" | "mov" | "webm" => FileFormat::Video,
        "mp3" | "wav" | "m4a" | "ogg" | "flac" => FileFormat::Audio,
        _ => return None,
    })
}

/// A file's own name, without the folders it is in.
// kit: files/nameOf once ported
pub fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// What a file shows as in this window, or none where it doesn't: a phone's photo shows where the system can make a
/// JPEG of it.
pub fn shown_as(path: &str) -> Option<FileFormat> {
    shown_as_on(path, platform())
}

/// What a file shows as on `platform`.
pub fn shown_as_on(path: &str, platform: Platform) -> Option<FileFormat> {
    match format_of(path) {
        Some(FileFormat::Photo) if platform != Platform::Mac => None,
        format => format,
    }
}

/// Whether the window shows a file as what it is.
pub fn shows_file(path: &str) -> bool {
    shown_as(path).is_some()
}

/// Whether the window shows a file as what it is on `platform`.
pub fn shows_file_on(path: &str, platform: Platform) -> bool {
    shown_as_on(path, platform).is_some()
}

/// Whether a file is handed on to the app its kind has: never a drawing, whose app is a browser, which runs the scripts
/// in one.
pub fn has_own_app(path: &str) -> bool {
    format_of(path).is_some() && !path.to_ascii_lowercase().ends_with(".svg")
}

/// Whether a file is a phone's photo, which only a Mac reads.
pub(super) fn is_photo(path: &str) -> bool {
    format_of(path) == Some(FileFormat::Photo)
}

/// A file for the viewer's panel.
// kit: files/ViewedFile once ported
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewedFile {
    pub name: String,
    pub url: String,
}

/// A thread's file for the viewer: `name` where its path doesn't say it, as one sent with a message.
pub fn viewed_file(asked: FileAsked) -> ViewedFile {
    let called = asked
        .name
        .clone()
        .unwrap_or_else(|| name_of(&asked.path).to_owned());
    let named = name_of(&asked.path) != called;
    let url = file_url(&FileAsked {
        jpeg: is_photo(&called),
        // A path that is an id says nothing of what the file is: its name does.
        name: named.then(|| called.clone()),
        ..asked
    });
    ViewedFile { name: called, url }
}

/// An artifact's kind as the window draws it.
// kit: thread/CanvasKind once ported
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtifactKind {
    /// A file its viewer shows apart from a picture, which the contract calls both.
    File,
    Canvas(CanvasKind),
}

/// Whether a canvas's entry is a file the window shows in its own viewer, rather than a picture it draws (the
/// contract's `isFileEntry`).
pub fn is_file_entry(path: &str) -> bool {
    let lower = path.to_lowercase();
    let extension = lower.rsplit_once('.').map(|(_, tail)| tail).filter(|tail| {
        !tail.is_empty()
            && tail
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    });
    extension.is_some_and(|extension| {
        matches!(
            extension,
            "pdf"
                | "docx"
                | "xlsx"
                | "pptx"
                | "ipynb"
                | "csv"
                | "tsv"
                | "avif"
                | "bmp"
                | "ico"
                | "heic"
                | "heif"
                | "mp4"
                | "m4v"
                | "mov"
                | "webm"
                | "mp3"
                | "m4a"
                | "wav"
                | "ogg"
                | "flac"
        )
    })
}

/// An artifact's kind as the window draws it: a file its viewer shows apart from a picture, which the contract calls
/// both.
pub fn artifact_kind(kind: CanvasKind, entry: Option<&str>) -> ArtifactKind {
    match entry {
        Some(entry) if kind == CanvasKind::Picture && is_file_entry(entry) => ArtifactKind::File,
        _ => ArtifactKind::Canvas(kind),
    }
}

/// An artifact's version for the viewer.
pub fn viewed_canvas(canvas_id: &str, number: u32, entry: &str) -> ViewedFile {
    ViewedFile {
        name: name_of(entry).to_owned(),
        url: canvas_file_url(canvas_id, number, entry, is_photo(entry)),
    }
}
