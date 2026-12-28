//! What kind of picture bytes are, and how big (packages/contracts/src/pictures/pictures.ts), from their header alone.

/// The kind of picture the bytes are; none for anything the window doesn't draw.
pub fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && at(bytes, 8, b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

/// How big a picture is, in pixels, across and down, as its header says; none where it doesn't, or where it is cut short.
pub fn picture_size(bytes: &[u8], kind: &str) -> Option<(u32, u32)> {
    let (width, height) = match kind {
        "image/png" => (big32(bytes, 16)?, big32(bytes, 20)?),
        "image/gif" => (little16(bytes, 6)?, little16(bytes, 8)?),
        "image/jpeg" => jpeg_size(bytes)?,
        "image/webp" => webp_size(bytes)?,
        _ => return None,
    };
    (width > 0 && height > 0).then_some((width, height))
}

/// A JPEG's size, from its first frame's header: the markers are walked until one says it.
fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut from = 2;
    while from + 9 < bytes.len() {
        if *bytes.get(from)? != 0xff {
            return None;
        }
        match *bytes.get(from + 1)? {
            // Padding, and markers that stand alone, carry no length.
            0xff => from += 1,
            0xd8 | 0x01 | 0xd0..=0xd7 => from += 2,
            // A frame's header, of any coding but the tables that share its range.
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                return Some((big16(bytes, from + 7)?, big16(bytes, from + 5)?));
            }
            _ => from += 2 + big16(bytes, from + 2)? as usize,
        }
    }
    None
}

/// A WebP's size, from whichever of its three kinds of first chunk it has.
fn webp_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if at(bytes, 12, b"VP8 ") {
        Some((little16(bytes, 26)? & 0x3fff, little16(bytes, 28)? & 0x3fff))
    } else if at(bytes, 12, b"VP8L") {
        let bits = u32::from_le_bytes(of(bytes, 21)?);
        Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
    } else if at(bytes, 12, b"VP8X") {
        Some((little24(bytes, 24)? + 1, little24(bytes, 27)? + 1))
    } else {
        None
    }
}

fn at(bytes: &[u8], from: usize, mark: &[u8]) -> bool {
    bytes.get(from..).is_some_and(|rest| rest.starts_with(mark))
}

fn of<const N: usize>(bytes: &[u8], from: usize) -> Option<[u8; N]> {
    bytes.get(from..from + N)?.try_into().ok()
}

fn big16(bytes: &[u8], from: usize) -> Option<u32> {
    of(bytes, from).map(|two| u16::from_be_bytes(two).into())
}

fn big32(bytes: &[u8], from: usize) -> Option<u32> {
    of(bytes, from).map(u32::from_be_bytes)
}

fn little16(bytes: &[u8], from: usize) -> Option<u32> {
    of(bytes, from).map(|two| u16::from_le_bytes(two).into())
}

/// A 24-bit number, least significant byte first, as WebP's extended header has them.
fn little24(bytes: &[u8], from: usize) -> Option<u32> {
    let [a, b, c] = of(bytes, from)?;
    Some(u32::from_le_bytes([a, b, c, 0]))
}
