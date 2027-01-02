//! An HTML canvas's files, served at its address (ADR-104): `CANVAS_HEADERS`, `GROUND_PAGE` and the request answering
//! of `serveCanvas` in `apps/desktop/src/main/canvases/serve.ts`, as a pure function the helper calls for every canvas
//! request. The canvas is the origin (`althar-canvas://<id>/`), a version the path under it (`/v3/`), so an address
//! always gives the same bytes. Only versions the window opened are served, from the manifest it named by digest.
//!
//! What Electron did that can't be had: `protocol.handle` on the project's session and the `Response` it returned;
//! here the answer is a status, headers and bytes for the helper to hand to CEF. It reads with `std::fs`, blocking.

use std::path::Path;

use super::address::{BOARDS_GROUND, canvas_address_of};
use super::download_files::{BOARD_PRINT, board_print_at};
use super::manifest::{artifact_path, file_in, is_digest, manifest_at};

/// What every answer says of itself, apart from its type.
pub const CANVAS_HEADERS: [(&str, &str); 4] = [
    (
        "content-security-policy",
        "object-src 'none'; frame-ancestors 'self'; base-uri 'self'",
    ),
    ("x-content-type-options", "nosniff"),
    // A version never changes.
    ("cache-control", "private, max-age=31536000, immutable"),
    ("cross-origin-resource-policy", "same-origin"),
];

/// The ground of a canvas of boards, Althar's own empty page: what the ground's script builds the boards on, at the
/// version's own origin so it reaches into them. It has no script of its own.
pub const GROUND_PAGE: &str = "<!doctype html><html><head><meta charset=\"utf-8\"><title></title><link rel=\"stylesheet\" href=\"tokens.css\"></head><body></body></html>";

/// What a canvas request is answered with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl CanvasResponse {
    fn bare(status: u16) -> CanvasResponse {
        CanvasResponse {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// The header of a name, as `Headers.get` finds it.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// The headers every answer carries, then the type (and anything else) of its own; a header named again replaces the
/// one in its place.
fn headers_with(extra: &[(&str, String)]) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = CANVAS_HEADERS
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    for (name, value) in extra {
        match headers.iter_mut().find(|(key, _)| key == name) {
            Some(had) => had.1 = value.clone(),
            None => headers.push((name.to_string(), value.clone())),
        }
    }
    headers
}

/// Answers a request for a canvas address from the store at `root`: the file of the version the window opened, or
/// Althar's tokens at `/.althar/tokens.css`, or 404 for anything else. `opened` is the manifest digest the window
/// opened a version at, by its canvas's host and number (`Opened`); `tokens` is the text of `tokens.css`.
pub fn serve_canvas(
    root: &Path,
    opened: &dyn Fn(&str, u32) -> Option<String>,
    tokens: &dyn Fn() -> String,
    method: &str,
    url: &str,
) -> CanvasResponse {
    if method != "GET" && method != "HEAD" {
        return CanvasResponse::bare(405);
    }
    let head = method == "HEAD";
    let missing = || CanvasResponse::bare(404);
    let Some(asked) = canvas_address_of(url) else {
        return missing();
    };
    let Some(digest) = opened(&asked.host, asked.version).filter(|digest| is_digest(digest)) else {
        return missing();
    };
    if asked.path == ".althar/tokens.css" {
        return CanvasResponse {
            status: 200,
            headers: headers_with(&[("content-type", "text/css; charset=utf-8".into())]),
            body: tokens().into_bytes(),
        };
    }
    if asked.path == BOARDS_GROUND {
        return CanvasResponse {
            status: 200,
            headers: headers_with(&[("content-type", "text/html; charset=utf-8".into())]),
            body: if head {
                Vec::new()
            } else {
                GROUND_PAGE.as_bytes().to_vec()
            },
        };
    }
    let Some(manifest) = manifest_at(root, &digest) else {
        return missing();
    };
    if asked.path == BOARD_PRINT {
        let Some(html) = board_print_at(root, &manifest, &asked.host, asked.version, url) else {
            return missing();
        };
        return CanvasResponse {
            status: 200,
            headers: headers_with(&[
                ("content-type", "text/html; charset=utf-8".into()),
                (
                    "content-security-policy",
                    format!(
                        "{}; default-src 'none'; frame-src 'self'; img-src 'self'; style-src 'unsafe-inline'",
                        CANVAS_HEADERS[0].1
                    ),
                ),
            ]),
            body: if head { Vec::new() } else { html.into_bytes() },
        };
    }
    let Some(file) = file_in(&manifest, &asked.path).filter(|file| is_digest(&file.sha256)) else {
        return missing();
    };
    let Ok(bytes) = std::fs::read(artifact_path(root, &file.sha256)) else {
        return missing();
    };
    CanvasResponse {
        status: 200,
        headers: headers_with(&[
            ("content-type", file.kind.clone()),
            ("content-length", bytes.len().to_string()),
        ]),
        body: if head { Vec::new() } else { bytes },
    }
}
