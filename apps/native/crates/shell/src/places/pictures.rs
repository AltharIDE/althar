//! Pictures the person sends with a message, as images (the renderer's `shared/items/images.ts`, and the contract's
//! `pictures.ts`): the bytes are believed, not the name, and only PNG, JPEG, GIF and WebP go. One larger than
//! [`EDGE`] on its long side, or than [`BYTES`], is drawn smaller first; one still too large, or a file over
//! [`INPUT_LIMIT`], is refused. The runtime checks again whatever arrives.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, Rgba, RgbaImage};

/// The largest file read at all.
pub const INPUT_LIMIT: u64 = 50 * 1024 * 1024;
/// Bytes in one image, as sent.
const BYTES: usize = althar_client::limits::IMAGE_BYTES as usize;
/// Pixels on an image's long side that are sent as they are (`MESSAGE_IMAGES.edge`).
const EDGE: u32 = 2000;
/// The most a picture may take decoded, in bytes, as GPUI has it (its `fitted_image.rs`): its header says how large it is
/// before a byte of it is read, and the room for one that claims more than there is would end the app.
const DECODED: u64 = 1 << 30;
/// How well a JPEG drawn smaller keeps it, as the window's canvas was told (0.88).
const QUALITY: u8 = 88;

/// What the bytes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl Kind {
    pub fn of(bytes: &[u8]) -> Option<Kind> {
        if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
            Some(Kind::Png)
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            Some(Kind::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Kind::Gif)
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            Some(Kind::Webp)
        } else {
            None
        }
    }

    fn format(self) -> ImageFormat {
        match self {
            Kind::Png => ImageFormat::Png,
            Kind::Jpeg => ImageFormat::Jpeg,
            Kind::Gif => ImageFormat::Gif,
            Kind::Webp => ImageFormat::WebP,
        }
    }
}

/// Why a picture can't go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    TooLarge,
    Unsupported,
}

/// A picture ready to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub kind: Kind,
    /// Its bytes in base64, as they go.
    pub data: String,
    /// Its SHA-256, as the store names it.
    pub digest: String,
    pub bytes: usize,
    pub size: Option<(u32, u32)>,
}

impl Picture {
    /// Its bytes, as they go.
    pub fn sent(&self) -> Vec<u8> {
        STANDARD.decode(&self.data).unwrap_or_default()
    }
}

/// Reads a picture's bytes to send, drawn smaller where it is large. Slow for a large one: off the window's thread.
pub fn read(bytes: Vec<u8>) -> Result<Picture, Refused> {
    if bytes.len() as u64 > INPUT_LIMIT {
        return Err(Refused::TooLarge);
    }
    let kind = Kind::of(&bytes).ok_or(Refused::Unsupported)?;
    let size = size_of(&bytes, kind);
    let large = size.is_some_and(|(width, height)| width.max(height) > EDGE);
    let (bytes, kind, size) = if large || bytes.len() > BYTES {
        // One that can't be drawn goes as it is, where it isn't too many bytes: the agent makes it smaller itself.
        match smaller(&bytes, kind, EDGE) {
            Some((bytes, kind, size)) => (bytes, kind, Some(size)),
            None => (bytes, kind, size),
        }
    } else {
        (bytes, kind, size)
    };
    if bytes.len() > BYTES {
        return Err(Refused::TooLarge);
    }
    Ok(Picture {
        kind,
        digest: digest_of(&bytes),
        bytes: bytes.len(),
        data: STANDARD.encode(&bytes),
        size,
    })
}

/// Bytes' SHA-256, as the store names them.
fn digest_of(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The widest a smaller copy is made: a shot alone at the thread's width, at twice its pixels (`THUMB_WIDTH`).
const THUMB: u32 = 1120;

/// A picture an address asks for (apps/desktop/src/main/places/pictureAddress.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub digest: String,
    /// Its smaller copy.
    pub smaller: bool,
}

impl Asked {
    /// What `althar-picture://shot/<digest>`, with `?w=1120` for its smaller copy, asks for; none for anything else.
    pub fn of(address: &str) -> Option<Asked> {
        let asked = address.strip_prefix("althar-picture://shot/")?;
        let (digest, smaller) = match asked.split_once('?') {
            None => (asked, false),
            Some((digest, "w=1120")) => (digest, true),
            Some(_) => return None,
        };
        let named = digest.len() == 64
            && digest
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        named.then(|| Asked {
            digest: digest.to_owned(),
            smaller,
        })
    }
}

/// The artifact store the runtime keeps in the profile, as the window reads its pictures: by their digests, never by a
/// path (apps/desktop/src/main/places/pictures.ts). Blocking: off the window's thread.
#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Store {
        Store { root }
    }

    /// A picture's bytes as the store has them.
    pub fn read(&self, digest: &str) -> Option<Vec<u8>> {
        fs::read(self.root.join(digest.get(..2)?).join(digest)).ok()
    }

    /// Keeps a picture a workspace elsewhere had, so it is fetched once: only bytes whose digest is the one asked for, so
    /// another's are never served under its name. Whether they are.
    pub fn keep(&self, digest: &str, bytes: &[u8]) -> bool {
        let Some(folder) = digest.get(..2) else {
            return false;
        };
        if digest_of(bytes) != digest {
            return false;
        }
        // Served either way.
        let _ = write_aside(&self.root.join(folder), digest, bytes);
        true
    }

    /// What is drawn for `asked`, from the picture's `bytes`: them as they are, or its smaller copy, made once and kept
    /// beside the store, so a thread of large screenshots decodes small pictures. None for what isn't a picture.
    pub fn drawn(&self, asked: &Asked, bytes: Vec<u8>) -> Option<Vec<u8>> {
        let kind = Kind::of(&bytes)?;
        if !asked.smaller {
            return Some(bytes);
        }
        let folder = self.root.join("smaller");
        let name = |ending: &str| format!("{}-{THUMB}.{ending}", asked.digest);
        if let Some(kept) = ["png", "jpg"]
            .into_iter()
            .find_map(|ending| fs::read(folder.join(name(ending))).ok())
        {
            return Some(kept);
        }
        // Only as wide as it is asked for: one narrower is drawn as it is, an animated one too.
        let (width, height) = size_of(&bytes, kind)?;
        if width <= THUMB {
            return Some(bytes);
        }
        let edge = (f64::from(width.max(height)) * f64::from(THUMB) / f64::from(width)).round();
        let Some((copy, kind, _)) = smaller(&bytes, kind, edge as u32) else {
            return Some(bytes);
        };
        let ending = if kind == Kind::Jpeg { "jpg" } else { "png" };
        // Kept for next time where it can be; served either way.
        let _ = write_aside(&folder, &name(ending), &copy);
        Some(copy)
    }
}

/// Writes a file under a name of its own first, so neither a half-written one nor one two reads made at once is served.
fn write_aside(folder: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    let aside = folder.join(format!(".{name}.{}", uuid::Uuid::new_v4()));
    let written = fs::write(&aside, bytes).and_then(|()| fs::rename(&aside, folder.join(name)));
    if written.is_err() {
        let _ = fs::remove_file(&aside);
    }
    written
}

/// A picture's size, as its header says it.
fn size_of(bytes: &[u8], kind: Kind) -> Option<(u32, u32)> {
    ImageReader::with_format(Cursor::new(bytes), kind.format())
        .into_dimensions()
        .ok()
        .filter(|(width, height)| *width > 0 && *height > 0)
}

/// Draws it at most `edge` on its long side: a PNG, GIF or WebP as a PNG, which keeps what is clear in it; a JPEG, or a
/// PNG still too large, as a JPEG on white. None where it can't be drawn.
fn smaller(bytes: &[u8], kind: Kind, edge: u32) -> Option<(Vec<u8>, Kind, (u32, u32))> {
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), kind.format())
        .into_decoder()
        .ok()?;
    if decoder.total_bytes() > DECODED {
        return None;
    }
    // A photograph taken sideways is drawn upright, as the window draws it: what turns it isn't kept.
    let turned = decoder.orientation().ok()?;
    let mut drawn = DynamicImage::from_decoder(decoder).ok()?;
    drawn.apply_orientation(turned);
    let (width, height) = (drawn.width(), drawn.height());
    let scale = (f64::from(edge) / f64::from(width.max(height))).min(1.0);
    let sized = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    let drawn = if scale < 1.0 {
        drawn.resize_exact(
            sized(width),
            sized(height),
            image::imageops::FilterType::Triangle,
        )
    } else {
        drawn
    };
    let size = (drawn.width(), drawn.height());
    if kind != Kind::Jpeg {
        let mut png = Vec::new();
        drawn
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .ok()?;
        if png.len() <= BYTES {
            return Some((png, Kind::Png, size));
        }
    }
    let mut jpeg = Vec::new();
    on_white(&drawn)
        .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, QUALITY))
        .ok()?;
    Some((jpeg, Kind::Jpeg, size))
}

/// A JPEG has nothing clear in it: what is, is drawn on white.
fn on_white(drawn: &DynamicImage) -> DynamicImage {
    let mut paper = RgbaImage::from_pixel(drawn.width(), drawn.height(), Rgba([255; 4]));
    image::imageops::overlay(&mut paper, &drawn.to_rgba8(), 0, 0);
    DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(paper).to_rgb8())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(
            width,
            height,
            Rgba([10, 20, 30, 255]),
        ))
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .expect("a picture");
        bytes
    }

    #[test]
    fn a_picture_goes_as_it_is_with_its_size_and_its_digest() {
        let bytes = png(40, 20);
        let read = read(bytes.clone()).expect("read");
        assert_eq!((read.kind, read.size), (Kind::Png, Some((40, 20))));
        assert_eq!(read.data, STANDARD.encode(&bytes));
        assert_eq!((read.bytes, read.digest.len()), (bytes.len(), 64));
    }

    #[test]
    fn a_large_one_is_drawn_smaller_its_shape_kept() {
        let read = read(png(4000, 1000)).expect("read");
        assert_eq!((read.kind, read.size), (Kind::Png, Some((2000, 500))));
        let drawn = STANDARD.decode(read.data).expect("base64");
        assert_eq!(size_of(&drawn, Kind::Png), Some((2000, 500)));
    }

    #[test]
    fn an_address_asks_for_a_digest_and_its_smaller_copy_and_nothing_else() {
        let digest = "a1".repeat(32);
        let asked = |smaller| {
            Some(Asked {
                digest: digest.clone(),
                smaller,
            })
        };
        let at = format!("althar-picture://shot/{digest}");
        assert_eq!(Asked::of(&at), asked(false));
        assert_eq!(Asked::of(&format!("{at}?w=1120")), asked(true));
        for other in [
            format!("{at}?w=9"),
            format!("https://shot/{digest}"),
            "althar-picture://shot/../../desktop.json".to_owned(),
        ] {
            assert_eq!(Asked::of(&other), None, "{other}");
        }
    }

    #[test]
    fn a_picture_is_served_from_the_store_and_its_smaller_copy_made_once() {
        let place = tempfile::tempdir().expect("a folder");
        let store = Store::new(place.path().to_owned());
        let bytes = png(2240, 600);
        let digest = digest_of(&bytes);
        assert_eq!(store.read(&digest), None);
        assert!(!store.keep(&digest, b"another's"));
        assert!(store.keep(&digest, &bytes));
        assert_eq!(store.read(&digest).as_ref(), Some(&bytes));
        let asked = Asked {
            digest: digest.clone(),
            smaller: true,
        };
        let copy = store.drawn(&asked, bytes.clone()).expect("drawn");
        assert_eq!(size_of(&copy, Kind::Png), Some((1120, 300)));
        let kept = place.path().join(format!("smaller/{digest}-1120.png"));
        assert_eq!(fs::read(kept).ok(), Some(copy));
        let whole = Asked {
            smaller: false,
            ..asked
        };
        assert_eq!(store.drawn(&whole, bytes.clone()), Some(bytes));
        assert_eq!(store.drawn(&whole, b"<svg/>".to_vec()), None);
    }

    #[test]
    fn what_isnt_one_of_the_four_kinds_is_refused_whatever_its_name() {
        assert_eq!(read(b"<svg/>".to_vec()), Err(Refused::Unsupported));
        assert_eq!(read(Vec::new()), Err(Refused::Unsupported));
    }

    #[test]
    fn one_that_says_it_is_larger_than_can_be_held_goes_as_it_is_and_is_drawn_by_nobody_here() {
        // The header of a PNG of 400,000 pixels a side, its checksum with it, and no pixels: 640 GB decoded.
        let mut vast = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        vast.extend(400_000u32.to_be_bytes());
        vast.extend(400_000u32.to_be_bytes());
        vast.extend([8, 6, 0, 0, 0]);
        vast.extend(0x659b9263u32.to_be_bytes());
        vast.extend(b"\0\0\0\0IDAT\x35\xaf\x06\x1e\0\0\0\0IEND\xaeB`\x82");
        assert_eq!(size_of(&vast, Kind::Png), Some((400_000, 400_000)));
        assert_eq!(smaller(&vast, Kind::Png, EDGE), None);
        assert_eq!(read(vast.clone()).expect("read").sent(), vast);
    }

    #[test]
    fn one_whose_header_says_a_large_size_but_cant_be_drawn_goes_as_it_is() {
        let mut cut = png(4000, 1000);
        cut.truncate(60);
        let read = read(cut.clone()).expect("read");
        assert_eq!((read.bytes, read.size), (cut.len(), Some((4000, 1000))));
    }
}
