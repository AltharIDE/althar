//! Where a canvas's files are served and what an address names: `canvasHost`, `canvasAddress` and `canvasAddressOf` of
//! `packages/contracts/src/canvases/canvases.ts`, with the paths and the scheme they use. A canvas is the origin
//! (`althar-canvas://<host>/`), a version the path under it (`/v3/`).
//!
//! Electron's `URL` and `encodeURIComponent` / `decodeURIComponent` are had here as the `url` crate's parser and
//! the same two functions written out (the `url` crate's own percent-encoding is not a public API).

use url::Url;

/// The scheme an HTML canvas is served on.
pub const CANVAS_SCHEME: &str = "althar-canvas";

/// The path under a version's address where Althar's own ground for a canvas of boards is served.
pub const BOARDS_GROUND: &str = ".althar/boards.html";

/// The entry of a canvas of boards.
pub const BOARDS_ENTRY: &str = "canvas.json";

/// A path inside a canvas that is Althar's own, which a publish refuses.
pub fn is_reserved_canvas_path(path: &str) -> bool {
    path == ".althar" || path.starts_with(".althar/")
}

/// A canvas's origin's host: its id's hex, as a host must be lowercase letters and digits.
pub fn canvas_host(canvas_id: &str) -> &str {
    // `indexOf` gives -1 for none, and `slice(0)` is the whole id.
    canvas_id
        .find('_')
        .map_or(canvas_id, |at| &canvas_id[at + 1..])
}

/// `encodeURIComponent`.
pub fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `decodeURIComponent`; `None` where it would throw (a bad escape, or bytes that aren't UTF-8).
pub fn decode_component(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let pair = bytes.get(at + 1..at + 3)?;
            let digits = std::str::from_utf8(pair).ok()?;
            if !pair.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(digits, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Where a file of a version is served: the canvas is the origin, the version the path under it.
pub fn canvas_address(canvas_id: &str, version: u32, path: &str) -> String {
    let path: Vec<String> = path.split('/').map(encode_component).collect();
    format!(
        "{CANVAS_SCHEME}://{}/v{version}/{}",
        canvas_host(canvas_id),
        path.join("/")
    )
}

/// What an address names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasAddress {
    pub host: String,
    pub version: u32,
    pub path: String,
}

/// What an address names: the canvas's host, the version and the path in it; `None` for one that isn't a version's file.
pub fn canvas_address_of(address: &str) -> Option<CanvasAddress> {
    let url = Url::parse(address).ok()?;
    let host = url.host_str()?;
    if url.scheme() != CANVAS_SCHEME
        || host.len() != 32
        || !host
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    // `/^\/v([1-9][0-9]{0,8})\/(.*)$/`
    let rest = url.path().strip_prefix("/v")?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 9 || rest.starts_with('0') {
        return None;
    }
    let (number, path) = rest.split_at(digits);
    let path = path.strip_prefix('/')?;
    let path = if path.is_empty() {
        String::new()
    } else {
        path.split('/')
            .map(decode_component)
            .collect::<Option<Vec<_>>>()?
            .join("/")
    };
    Some(CanvasAddress {
        host: host.to_string(),
        version: number.parse().ok()?,
        path,
    })
}
