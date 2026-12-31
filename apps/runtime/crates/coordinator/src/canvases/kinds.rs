//! What a canvas may be (packages/contracts/src/canvases/canvases.ts): its name, how it is drawn, what one version holds,
//! and the manifest of its files.

use std::cmp::Ordering;

use althar_kit::js::length;
use althar_record::fields;
use althar_record::json::{Json, sha256_hex_of};
use serde::Deserialize;

use super::boards::BOARDS_ENTRY;
use super::files::CopyFile;

/// Files in one version, as many as one message's folder.
pub const FILES: usize = 2000;
/// Bytes in all of a version's files.
pub const BYTES: u64 = 100 * 1024 * 1024;
/// Bytes in one file.
pub const FILE: u64 = 50 * 1024 * 1024;
/// A name's and a group's characters.
pub const NAME: usize = 60;
/// A title's characters.
pub const TITLE: usize = 120;
/// A note's characters, and a comment's.
pub const NOTE: usize = 2000;

/// Where an agent's working copies are, in the folder it starts from.
pub const FOLDER: &str = ".althar/canvases";

/// Lowercase words, with one hyphen between two.
fn is_words(name: &str) -> bool {
    let word = |word: &str| {
        let mut bytes = word.bytes();
        !word.is_empty() && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    name.split('-').all(word)
}

/// A canvas's name, and a group's, as an agent and the person can say it (`login-flow`).
pub fn is_name(name: &str) -> bool {
    length(name) <= NAME && is_words(name)
}

/// A canvas's title from its name, where the agent gave none: `login-flow` is Login flow.
pub fn title_from(name: &str) -> String {
    let words = name.replace('-', " ");
    let mut letters = words.chars();
    let first = letters.next().map(|first| first.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

/// A version's number as a copy's path has it, which starts with no zero.
fn is_number(text: &str, from: u32, longest: usize) -> bool {
    text.len() <= longest
        && !text.starts_with('0')
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && text
            .parse::<u128>()
            .is_ok_and(|number| number >= from.into())
}

/// A copy's path, as an agent names it with `from`: a canvas's name, or one set aside (`login-flow@4`, `login-flow@4-2`).
pub fn is_copy_path(path: &str) -> bool {
    let Some((name, aside)) = path.split_once('@') else {
        return is_words(path);
    };
    let (version, place) = match aside.split_once('-') {
        Some((version, place)) => (version, Some(place)),
        None => (aside, None),
    };
    is_words(name)
        && is_number(version, 1, 9)
        && place.is_none_or(|place| is_number(place, 2, usize::MAX))
}

/// A path inside a canvas that is Althar's own, which a publish refuses.
pub fn is_reserved(path: &str) -> bool {
    path == ".althar" || path.starts_with(".althar/")
}

fn extension_of(path: &str) -> String {
    let lower = path.to_lowercase();
    let extension = lower.rsplit_once('.').map(|(_, extension)| extension);
    let plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    let extension = extension.filter(|extension| extension.bytes().all(plain));
    extension.unwrap_or_default().to_owned()
}

/// Whether a canvas's entry is a file the window shows in its own viewer, rather than a picture it draws. Its kind is
/// `picture` all the same: a client from before the viewer knows no other, and shows its name.
pub fn is_file_entry(path: &str) -> bool {
    matches!(
        extension_of(path).as_str(),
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
}

/// How a canvas whose entry is at `path` is drawn; none for an entry Althar can't draw.
pub fn kind_of(path: &str) -> Option<&'static str> {
    if path == BOARDS_ENTRY {
        return Some("boards");
    }
    match extension_of(path).as_str() {
        "md" | "markdown" => Some("markdown"),
        "mmd" | "mermaid" => Some("mermaid"),
        "svg" => Some("svg"),
        "png" | "jpg" | "jpeg" | "gif" | "webp" => Some("picture"),
        "html" | "htm" => Some("html"),
        _ => is_file_entry(path).then_some("picture"),
    }
}

/// The type a file of a canvas is served as, by its extension; anything else as bytes.
pub fn media_type_of(path: &str) -> &'static str {
    match extension_of(path).as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "md" | "markdown" => "text/markdown; charset=utf-8",
        "mmd" | "mermaid" | "txt" => "text/plain; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

/// A file of a version: its path inside the canvas (with `/`), its digest in the artifact store, its size and its type.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct File {
    pub path: String,
    pub sha256: String,
    pub size: f64,
    #[serde(rename = "type")]
    pub media_type: String,
}

/// A version's manifest, kept in the artifact store by its own digest: the file drawn first, and every file, by path.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Manifest {
    pub entry: String,
    pub files: Vec<File>,
}

/// Paths in the order JavaScript puts texts in: by their UTF-16 units.
pub fn in_order(one: &str, other: &str) -> Ordering {
    one.encode_utf16().cmp(other.encode_utf16())
}

impl Manifest {
    /// The manifest of a copy's files, with the entry drawn first.
    pub fn of(entry: &str, files: &[CopyFile]) -> Self {
        let file = |file: &CopyFile| File {
            path: file.path.clone(),
            sha256: sha256_hex_of(&file.bytes),
            size: file.bytes.len() as f64,
            media_type: media_type_of(&file.path).to_owned(),
        };
        Self {
            entry: entry.to_owned(),
            files: files.iter().map(file).collect(),
        }
    }

    /// Its bytes: its files in path order, so the same files are always the same digest.
    pub fn bytes(&self) -> Vec<u8> {
        let mut files: Vec<&File> = self.files.iter().collect();
        files.sort_by(|one, other| in_order(&one.path, &other.path));
        let file = |file: &File| {
            fields! {
                "path" => file.path.as_str(),
                "sha256" => file.sha256.as_str(),
                "size" => file.size as i64,
                "type" => file.media_type.as_str(),
            }
        };
        let files = files.into_iter().map(file).collect();
        let written = fields! { "entry" => self.entry.as_str(), "files" => Json::List(files) };
        written.text().into_bytes()
    }

    /// Read from its bytes; none where they are no manifest.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }
}
