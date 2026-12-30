//! What an agent hands back beside its words, as a thread item keeps it (packages/runtime/src/store/artifacts/handed.ts;
//! docs/architecture/07): a picture's bytes go to the artifact store and the item keeps what it is and its digest; a file
//! it wrote or pointed at is kept by its path, never its contents.

use std::path::{Path, PathBuf};

use althar_agents::connection::{Handed, Held, ToolContent};
use althar_domain::{ArtifactKind, Sensitivity};
use althar_kit::js::patterns;
use althar_record::json::Json;
use althar_record::{Ledger, fields};

use super::output::Output;
use super::{About, Artifacts, Subject, picture_size, picture_type};
use crate::system::paths;

/// The largest picture kept, in bytes: a screenshot of a long page fits; anything larger is noted, not kept.
pub const PICTURE_KEPT: usize = 20 * 1024 * 1024;

patterns! {
    PICTURE_NAME = any_case(r"\.(png|jpe?g|gif|webp)$");
    SCHEME = any_case(r"^[a-z][a-z0-9+.-]*:");
}

/// Where what is handed back lands: the item, its project, and the folders the agent works in.
#[derive(Clone, Debug)]
pub struct Place {
    pub project_id: String,
    pub item_id: String,
    pub folders: Vec<String>,
}

/// Pictures and files, each as an item keeps it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HandedNow {
    pub pictures: Vec<Json>,
    pub files: Vec<Json>,
}

impl HandedNow {
    pub fn is_empty(&self) -> bool {
        self.pictures.is_empty() && self.files.is_empty()
    }

    /// Its pictures and its files as an item keeps them, each only where there is any.
    pub fn kept(&self) -> (Option<Vec<Json>>, Option<Vec<Json>>) {
        let any = |of: &Vec<Json>| (!of.is_empty()).then(|| of.clone());
        (any(&self.pictures), any(&self.files))
    }

    /// Adds what is new to what an item had: pictures by digest (or name, for one not kept), files by path and how.
    #[must_use]
    pub fn and(mut self, now: Self) -> Self {
        let new = |picture: &Json, had: &[Json]| {
            let same = |known: &Json, name| known.get(name) == picture.get(name);
            !had.iter().any(|known| match picture.get("sha256") {
                Some(Json::Null) => ["sha256", "name", "bytes"]
                    .iter()
                    .all(|name| same(known, name)),
                _ => same(known, "sha256"),
            })
        };
        let pictures = now.pictures.into_iter();
        let pictures: Vec<Json> = pictures.filter(|one| new(one, &self.pictures)).collect();
        self.pictures.extend(pictures);
        let new = |file: &Json, had: &[Json]| {
            let same = |known: &Json| {
                ["path", "how"]
                    .iter()
                    .all(|name| known.get(name) == file.get(name))
            };
            !had.iter().any(same)
        };
        let files = now.files.into_iter();
        let files: Vec<Json> = files.filter(|one| new(one, &self.files)).collect();
        self.files.extend(files);
        self
    }
}

/// The bytes of a picture handed back, before they are kept, or what is noted of one that isn't.
enum Seen {
    Bytes {
        bytes: Vec<u8>,
        claimed: String,
        name: Option<String>,
    },
    TooLarge {
        media_type: String,
        bytes: usize,
        name: Option<String>,
    },
    File(Json),
    Nothing,
}

/// Why a picture wasn't kept, as its item says it.
pub(crate) fn unkept(media_type: &str, bytes: usize, name: Option<String>, why: &str) -> Json {
    fields! {
        "artifactId" => Json::Null,
        "sha256" => Json::Null,
        "mediaType" => media_type,
        "bytes" => bytes as f64,
        "width" => Json::Null,
        "height" => Json::Null,
        "name" => name,
        "why" => why,
    }
}

/// What keeps what is handed back: the store of bytes and the record of them.
#[derive(Clone)]
pub struct Keeper {
    pub artifacts: Artifacts,
    pub ledger: Ledger,
}

impl Keeper {
    /// Keeps a picture's bytes, or says why not.
    pub async fn picture(
        &self,
        place: &Place,
        bytes: Vec<u8>,
        claimed: &str,
        name: Option<String>,
    ) -> Json {
        let (kind, count) = (picture_type(&bytes), bytes.len());
        if count > PICTURE_KEPT {
            return unkept(kind.unwrap_or(claimed), count, name, "too_large");
        }
        let Some(kind) = kind else {
            return unkept(claimed, count, name, "unsupported");
        };
        let size = picture_size(&bytes, kind);
        let side = |of: fn((u32, u32)) -> u32| size.map(|size| f64::from(of(size)));
        let about = About {
            project_id: place.project_id.clone(),
            media_type: kind.to_owned(),
            kind: ArtifactKind::Image,
            // A screenshot can show anything on the screen.
            sensitivity: Sensitivity::MayContainSecrets,
            subject: Subject::ItemPicture(place.item_id.clone()),
        };
        let kept = self.artifacts.keep(&self.ledger, bytes, about).await;
        let why = kept.is_none().then_some("unkept");
        fields! {
            "artifactId" => kept.as_ref().map(|kept| kept.id.as_str()),
            "sha256" => kept.as_ref().map(|kept| kept.sha256.as_str()),
            "mediaType" => kind,
            "bytes" => count as f64,
            "width" => side(|(width, _)| width),
            "height" => side(|(_, height)| height),
            "name" => name,
            "why" if why,
        }
    }

    /// Keeps a command's output once it ends, in the store; nothing printed is kept as no artifact (`keepOutput`).
    pub async fn output(&self, place: &Place, output: &Output) -> Json {
        if output.text.is_empty() {
            return output.kept(None);
        }
        let about = About {
            project_id: place.project_id.clone(),
            media_type: "text/plain; charset=utf-8".to_owned(),
            kind: ArtifactKind::Log,
            // What a command prints can hold anything: a token, a password.
            sensitivity: Sensitivity::MayContainSecrets,
            subject: Subject::ItemOutput(place.item_id.clone()),
        };
        let bytes = output.text.clone().into_bytes();
        let kept = self.artifacts.keep(&self.ledger, bytes, about).await;
        output.kept(
            kept.as_ref()
                .map(|kept| (kept.id.as_str(), kept.sha256.as_str())),
        )
    }

    /// What something handed back becomes: a picture kept, a file noted, or nothing (`handedNow`).
    pub async fn handed(&self, place: &Place, handed: &Handed) -> HandedNow {
        let (handed, folders) = (handed.clone(), place.folders.clone());
        // It may read a file: off the threads that answer.
        let seen = tokio::task::spawn_blocking(move || seen(handed, &folders)).await;
        self.kept(place, seen.unwrap_or(Seen::Nothing)).await
    }

    async fn kept(&self, place: &Place, seen: Seen) -> HandedNow {
        let picture = match seen {
            Seen::Nothing => return HandedNow::default(),
            Seen::File(file) => {
                return HandedNow {
                    files: vec![file],
                    ..HandedNow::default()
                };
            }
            Seen::TooLarge {
                media_type,
                bytes,
                name,
            } => unkept(&media_type, bytes, name, "too_large"),
            Seen::Bytes {
                bytes,
                claimed,
                name,
            } => self.picture(place, bytes, &claimed, name).await,
        };
        HandedNow {
            pictures: vec![picture],
            ..HandedNow::default()
        }
    }

    /// What a tool call's content and input hand back, kept: pictures, files it pointed at, and files it wrote whole or made
    /// (`handedByTool`). A file it wrote outside the folders it works in isn't handed back: it can't be read from there, and
    /// what an agent writes there is its own bookkeeping, not a document for the person.
    pub async fn by_tool(
        &self,
        place: &Place,
        content: &[ToolContent],
        raw_input: Option<&Json>,
        kind: &str,
    ) -> HandedNow {
        let mut now = HandedNow::default();
        for entry in content {
            match entry {
                ToolContent::Held(Held::Diff {
                    path,
                    created: true,
                    ..
                }) => now = now.and(wrote(place, path).await),
                ToolContent::Held(_) => {}
                ToolContent::Handed(handed) => now = now.and(self.handed(place, handed).await),
            }
        }
        match raw_input.and_then(wrote_whole).filter(|_| kind == "edit") {
            Some(whole) => now.and(wrote(place, whole).await),
            None => now,
        }
    }
}

/// What something handed back is, its bytes read where it is a picture. A picture a link points at is read only from inside
/// the folders the agent works in, or from a `data:` address; a link elsewhere, such as a web page, isn't followed.
fn seen(handed: Handed, folders: &[String]) -> Seen {
    match handed {
        Handed::Image {
            data,
            mime_type,
            uri,
        } => {
            let name = uri.as_deref().map(name_of);
            if decoded_length(&data) > PICTURE_KEPT {
                return Seen::TooLarge {
                    media_type: mime_type,
                    bytes: decoded_length(&data),
                    name,
                };
            }
            Seen::Bytes {
                bytes: decoded(&data),
                claimed: mime_type,
                name,
            }
        }
        Handed::Embedded {
            uri,
            mime_type: Some(mime_type),
            blob: Some(blob),
            ..
        } if mime_type.starts_with("image/") => Seen::Bytes {
            bytes: decoded(&blob),
            claimed: mime_type,
            name: Some(name_of(&uri)),
        },
        Handed::Embedded { .. } => Seen::Nothing,
        Handed::Link {
            uri,
            name,
            title,
            mime_type,
            size,
        } => {
            if let Some((claimed, data)) = data_in(&uri) {
                return Seen::Bytes {
                    bytes: decoded(data),
                    claimed: claimed.to_owned(),
                    name: title,
                };
            }
            let Some(path) = path_of(&uri, folders) else {
                return Seen::Nothing;
            };
            let Some(real) = inside(&path, folders) else {
                return Seen::Nothing;
            };
            if !picture_link(&uri, &name, mime_type.as_deref()) {
                return Seen::File(fields! {
                    "path" => path,
                    "how" => "linked",
                    "mediaType" => mime_type,
                    "bytes" => size,
                    "title" => title,
                });
            }
            let found = std::fs::metadata(&real)
                .ok()
                .filter(|found| found.is_file());
            let Some(found) = found else {
                return Seen::Nothing;
            };
            let named = if name == uri {
                name_of(&real.to_string_lossy())
            } else {
                name
            };
            let claimed = mime_type.unwrap_or_default();
            let bytes = usize::try_from(found.len()).unwrap_or(usize::MAX);
            if bytes > PICTURE_KEPT {
                return Seen::TooLarge {
                    media_type: claimed,
                    bytes,
                    name: Some(named),
                };
            }
            Seen::Bytes {
                bytes: std::fs::read(&real).unwrap_or_default(),
                claimed,
                name: Some(named),
            }
        }
    }
}

/// A `data:` address's type and its base64: `data:<type>[;…];base64,<data>`.
fn data_in(uri: &str) -> Option<(&str, &str)> {
    let (head, data) = uri.strip_prefix("data:")?.split_once(',')?;
    let kind = head.strip_suffix(";base64")?.split(';').next()?;
    (!kind.is_empty()).then_some((kind, data))
}

/// Whether a link points at a picture, by its type or its name.
fn picture_link(uri: &str, name: &str, mime_type: Option<&str>) -> bool {
    let address = uri.split(['?', '#']).next().unwrap_or_default();
    mime_type.is_some_and(|kind| kind.starts_with("image/"))
        || PICTURE_NAME.test(name)
        || PICTURE_NAME.test(address)
}

/// A path an agent named, as a file on this machine: from a `file://` address or a path, against the first folder when
/// relative.
fn path_of(uri: &str, folders: &[String]) -> Option<String> {
    if uri.starts_with("file://") {
        // A slash written as `%2F` is no part of a path, as Node has it.
        let escaped = uri.to_ascii_lowercase();
        if escaped.contains("%2f") || (cfg!(windows) && escaped.contains("%5c")) {
            return None;
        }
        let path = url::Url::parse(uri).ok()?.to_file_path().ok()?;
        return path.into_os_string().into_string().ok();
    }
    let paths = paths();
    // A path from the root first, as Windows' (C:\…) begins like an address's scheme.
    if paths.is_absolute(uri) {
        return Some(uri.to_owned());
    }
    if SCHEME.test(uri) {
        return None;
    }
    Some(paths.resolve(&[folders.first()?, uri]))
}

/// The file as it really is where it is inside one of the folders, links followed both sides, so none leads out of them.
pub fn inside(path: &str, folders: &[String]) -> Option<PathBuf> {
    let real = Path::new(path).canonicalize().ok()?;
    real_roots(folders)
        .iter()
        .any(|root| real.starts_with(root))
        .then_some(real)
}

/// The folders as they really are, those that exist.
fn real_roots(folders: &[String]) -> Vec<PathBuf> {
    let real = |folder: &String| Path::new(folder).canonicalize().ok();
    folders.iter().filter_map(real).collect()
}

/// A file the agent wrote, named from where it works, whole, so it is read from there and not from a repository's root:
/// nothing for one outside its folders.
async fn wrote(place: &Place, path: &str) -> HandedNow {
    let (folders, path) = (place.folders.clone(), path.to_owned());
    let whole = tokio::task::spawn_blocking(move || {
        let paths = paths();
        let whole = match folders.first() {
            Some(cwd) if !paths.is_absolute(&path) => paths.resolve(&[cwd, &path]),
            _ => path,
        };
        // One there is judged by where it really is, so no link leads out; one gone since it was written, by its name.
        let within = match Path::new(&whole).canonicalize() {
            Ok(real) => real_roots(&folders)
                .iter()
                .any(|root| real.starts_with(root)),
            Err(_) => {
                let named = PathBuf::from(paths.resolve(&[&whole]));
                let root = |folder: &String| named.starts_with(paths.resolve(&[folder]));
                folders.iter().any(root)
            }
        };
        within.then_some(whole)
    });
    let Ok(Some(whole)) = whole.await else {
        return HandedNow::default();
    };
    let file = fields! {
        "path" => whole,
        "how" => "wrote",
        "mediaType" => Json::Null,
        "bytes" => Json::Null,
        "title" => Json::Null,
    };
    HandedNow {
        files: vec![file],
        ..HandedNow::default()
    }
}

/// A whole file an agent's input writes, as OpenCode's and Claude Code's write tools say it: its path and all of its
/// contents.
fn wrote_whole(raw_input: &Json) -> Option<&str> {
    raw_input.text_of("content")?;
    if raw_input.get("old_string").is_some() || raw_input.get("oldString").is_some() {
        return None;
    }
    let given = |name| raw_input.get(name).filter(|one| **one != Json::Null);
    match ["file_path", "filePath", "path"]
        .into_iter()
        .find_map(given)
    {
        Some(Json::Text(path)) if !path.is_empty() => Some(path),
        _ => None,
    }
}

fn name_of(path: &str) -> String {
    let parts = path.split(['\\', '/']);
    let last = parts.rev().find(|part| !part.is_empty());
    last.unwrap_or(path).to_owned()
}

/// A base64 string's length, as bytes, without decoding it.
pub fn decoded_length(base64: &str) -> usize {
    base64.trim_end_matches('=').len() * 3 / 4
}

/// Base64's bytes, of either alphabet; what isn't base64 is passed over, as Node does.
pub fn decoded(base64: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(base64.len() * 3 / 4);
    let (mut held, mut bits) = (0_u32, 0_u32);
    for byte in base64.bytes().take_while(|byte| *byte != b'=') {
        let six = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        held = (held << 6) | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    bytes
}
