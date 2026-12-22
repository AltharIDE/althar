//! Pictures the person sends with a message, as images (the renderer's `shared/items/images.ts`, and the contract's
//! `pictures.ts`): the bytes are believed, not the name, and only PNG, JPEG, GIF and WebP go. One larger than
//! [`EDGE`] on its long side, or than [`BYTES`], is drawn smaller first; one still too large, or a file over
//! [`INPUT_LIMIT`], is refused. The runtime checks again whatever arrives.

use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, Rgba, RgbaImage};

/// The largest file read at all.
pub const INPUT_LIMIT: u64 = 50 * 1024 * 1024;
/// Bytes in one image, as sent (`MESSAGE_IMAGES.bytes`).
const BYTES: usize = 5 * 1024 * 1024;
/// Pixels on an image's long side that are sent as they are (`MESSAGE_IMAGES.edge`).
const EDGE: u32 = 2000;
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
        match smaller(&bytes, kind) {
            Some((bytes, kind, size)) => (bytes, kind, Some(size)),
            None => (bytes, kind, size),
        }
    } else {
        (bytes, kind, size)
    };
    if bytes.len() > BYTES {
        return Err(Refused::TooLarge);
    }
    let digest = ring::digest::digest(&ring::digest::SHA256, &bytes);
    Ok(Picture {
        kind,
        digest: digest
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        bytes: bytes.len(),
        data: STANDARD.encode(&bytes),
        size,
    })
}

/// A picture's size, as its header says it.
fn size_of(bytes: &[u8], kind: Kind) -> Option<(u32, u32)> {
    ImageReader::with_format(Cursor::new(bytes), kind.format())
        .into_dimensions()
        .ok()
        .filter(|(width, height)| *width > 0 && *height > 0)
}

/// Draws it at most [`EDGE`] on its long side: a PNG, GIF or WebP as a PNG, which keeps what is clear in it; a JPEG, or a
/// PNG still too large, as a JPEG on white. None where it can't be drawn.
fn smaller(bytes: &[u8], kind: Kind) -> Option<(Vec<u8>, Kind, (u32, u32))> {
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), kind.format())
        .into_decoder()
        .ok()?;
    // A photograph taken sideways is drawn upright, as the window draws it: what turns it isn't kept.
    let turned = decoder.orientation().ok()?;
    let mut drawn = DynamicImage::from_decoder(decoder).ok()?;
    drawn.apply_orientation(turned);
    let (width, height) = (drawn.width(), drawn.height());
    let scale = (f64::from(EDGE) / f64::from(width.max(height))).min(1.0);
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
    fn what_isnt_one_of_the_four_kinds_is_refused_whatever_its_name() {
        assert_eq!(read(b"<svg/>".to_vec()), Err(Refused::Unsupported));
        assert_eq!(read(Vec::new()), Err(Refused::Unsupported));
    }

    #[test]
    fn one_whose_header_says_a_large_size_but_cant_be_drawn_goes_as_it_is() {
        let mut cut = png(4000, 1000);
        cut.truncate(60);
        let read = read(cut.clone()).expect("read");
        assert_eq!((read.bytes, read.size), (cut.len(), Some((4000, 1000))));
    }
}
