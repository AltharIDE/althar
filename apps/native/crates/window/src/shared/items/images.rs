//! Images the person sends with a message, as the window reads them (the renderer's `shared/items/images.ts`): what the
//! window drew a sent image from (its own bytes, the newest few), the images a message was sent with as the thread draws
//! them, and what goes for an image.
//!
//! Not ported here: `readImage` (a `File`'s bytes believed, hashed and drawn smaller on a canvas) and `shrinkInWindow`
//! (the canvas). Both serve the Chromium page the bytes came into; what native reads a dropped or pasted file with is
//! the host's (`crate::host`), which hands the composer its bytes whole. `ReadImage` is what it hands back.

use std::collections::{HashSet, VecDeque};
use std::sync::{LazyLock, PoisonError, RwLock};

use althar_contract::Picture;
use althar_words::words;
use serde::{Deserialize, Serialize};

use super::handed::bytes_text;

/// The largest file the window reads at all: anything larger is refused before it is read.
pub const INPUT_LIMIT: u64 = 50 * 1024 * 1024;

/// Images in one message (the contract's `MESSAGE_IMAGES.count`).
pub const MESSAGE_IMAGES_COUNT: usize = 10;
/// Bytes in one image, as sent (the contract's `MESSAGE_IMAGES.bytes`).
pub const MESSAGE_IMAGES_BYTES: usize = 5 * 1024 * 1024;
/// Pixels on an image's long side that are sent as they are (the contract's `MESSAGE_IMAGES.edge`).
pub const MESSAGE_IMAGES_EDGE: u32 = 2000;

/// The words of an image's sending: the images' own, and those that count.
pub fn too_many() -> String {
    words()
        .app
        .conversation
        .images
        .too_many(MESSAGE_IMAGES_COUNT as f64)
}

pub fn no_room() -> String {
    words()
        .app
        .conversation
        .images
        .no_room(MESSAGE_IMAGES_COUNT as f64)
}

/// The scheme the window reads pictures by: `althar-picture://shot/<digest>`, with `?w=` for a smaller copy.
pub const PICTURE_SCHEME: &str = "althar-picture";

/// The width a smaller copy is made at: a shot alone at the thread's width, at twice its pixels.
pub const THUMB_WIDTH: u32 = 1120;

/// A picture's address, for the window: the full picture, or its smaller copy.
pub fn picture_url(digest: &str, smaller: bool) -> String {
    if smaller {
        format!("{PICTURE_SCHEME}://shot/{digest}?w={THUMB_WIDTH}")
    } else {
        format!("{PICTURE_SCHEME}://shot/{digest}")
    }
}

/// The versions of canvases a picture is kept of as drawn, by their manifests: the app says each as it keeps it.
static STILLS: LazyLock<RwLock<HashSet<String>>> = LazyLock::new(RwLock::default);

/// A picture of the version with this manifest is kept from now on.
pub fn keep_still(manifest: &str) {
    let mut kept = STILLS.write().unwrap_or_else(PoisonError::into_inner);
    kept.insert(manifest.to_owned());
}

/// The address of the picture kept of a version as drawn, for its card; none where none is kept.
pub fn still_url(manifest: &str) -> Option<String> {
    let kept = STILLS.read().unwrap_or_else(PoisonError::into_inner);
    kept.contains(manifest)
        .then(|| format!("{PICTURE_SCHEME}://still/{manifest}"))
}

/// The kind of picture the bytes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PictureType {
    #[serde(rename = "image/png")]
    Png,
    #[serde(rename = "image/jpeg")]
    Jpeg,
    #[serde(rename = "image/gif")]
    Gif,
    #[serde(rename = "image/webp")]
    Webp,
}

impl PictureType {
    pub fn as_str(self) -> &'static str {
        match self {
            PictureType::Png => "image/png",
            PictureType::Jpeg => "image/jpeg",
            PictureType::Gif => "image/gif",
            PictureType::Webp => "image/webp",
        }
    }
}

/// An image read and ready to send.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadImage {
    pub name: String,
    pub media_type: PictureType,
    /// Its bytes in base64, as they go.
    pub data: String,
    /// Its SHA-256, as the store will name it.
    pub digest: String,
    pub bytes: usize,
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// What it is drawn from, small: its own bytes, as a `data:` address the window's policy allows.
    pub src: String,
}

/// What a message's image or file chip is.
// kit: foundations/AttachmentKind once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentKind {
    Image,
    File,
    Folder,
    Paste,
}

/// One attachment as the kit's You draws it.
// kit: thread/MessageAttachment once ported.
#[derive(Clone, Debug, PartialEq)]
pub struct MessageAttachment {
    pub id: String,
    pub kind: AttachmentKind,
    pub name: String,
    pub meta: String,
    pub failed: bool,
    pub src: Option<String>,
    pub thumb: Option<String>,
    pub original: Option<String>,
    pub opens: bool,
    pub width: Option<f64>,
    pub height: Option<f64>,
}

/// What this window sent, by digest, drawn from its own bytes: so a message shows its images the moment it is sent,
/// before the store has them, and from memory after. The newest few are kept.
#[derive(Debug, Default)]
pub struct Previews {
    kept: VecDeque<(String, String)>,
}

/// How many previews are kept.
const PREVIEWS_KEPT: usize = 40;

impl Previews {
    /// Keeps an image's bytes to draw it from, by its digest.
    pub fn remember(&mut self, digest: &str, src: &str) {
        self.kept.retain(|(each, _)| each != digest);
        self.kept.push_back((digest.to_owned(), src.to_owned()));
        while self.kept.len() > PREVIEWS_KEPT {
            self.kept.pop_front();
        }
    }

    /// What this window draws an image from, by its digest, where it sent it.
    pub fn preview_of(&self, digest: &str) -> Option<&str> {
        self.kept
            .iter()
            .find(|(each, _)| each == digest)
            .map(|(_, src)| src.as_str())
    }

    /// The images a message was sent with, as the kit's You draws them: from this window's own bytes where it has
    /// them, else from the store.
    pub fn sent_attachments(&self, pictures: &[Picture]) -> Vec<MessageAttachment> {
        let text = &words().app.conversation.images;
        pictures
            .iter()
            .enumerate()
            .map(|(index, picture)| {
                let name = picture
                    .name
                    .clone()
                    .unwrap_or_else(|| text.image((index + 1) as f64));
                let mut facts = Vec::new();
                if let (Some(width), Some(height)) = (picture.width, picture.height) {
                    facts.push(text.size(width.get(), height.get()));
                }
                facts.push(bytes_text(picture.bytes.get()));
                let mut attachment = MessageAttachment {
                    id: format!("{}:{index}", picture.digest.as_deref().unwrap_or("unkept")),
                    kind: AttachmentKind::Image,
                    name,
                    meta: facts.join(" · "),
                    failed: false,
                    src: None,
                    thumb: None,
                    original: None,
                    opens: false,
                    width: picture.width.map(|width| width.get()),
                    height: picture.height.map(|height| height.get()),
                };
                match &picture.digest {
                    None => attachment.failed = true,
                    Some(digest) => {
                        let own = self.preview_of(digest);
                        attachment.src =
                            Some(own.map_or_else(|| picture_url(digest, false), str::to_owned));
                        attachment.thumb =
                            Some(own.map_or_else(|| picture_url(digest, true), str::to_owned));
                        attachment.original = Some(picture_url(digest, false));
                    }
                }
                attachment
            })
            .collect()
    }
}

/// An image sent with a message, as its thread item names it once the store has it.
pub fn picture_of(image: &ReadImage) -> Picture {
    Picture {
        digest: Some(image.digest.clone()),
        media_type: image.media_type.as_str().to_owned(),
        bytes: (image.bytes as f64).into(),
        width: image.width.map(Into::into),
        height: image.height.map(Into::into),
        name: Some(image.name.clone()),
        unkept: None,
        extra: Default::default(),
    }
}

/// What goes for an image: its bytes, or, for one the store keeps already, its digest.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum SentImage {
    Data { data: String, name: String },
    Digest { digest: String, name: String },
}

pub fn sent_of(data: Option<&str>, digest: &str, name: &str) -> SentImage {
    match data {
        Some(data) => SentImage::Data {
            data: data.to_owned(),
            name: name.to_owned(),
        },
        None => SentImage::Digest {
            digest: digest.to_owned(),
            name: name.to_owned(),
        },
    }
}
