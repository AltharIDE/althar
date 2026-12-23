//! A file in the desktop's own viewer (`@althar/ui/files`), drawn by the helper: PDF, Office files, notebooks, tables,
//! films and sounds, read as Electron's window reads them. Its page (`scripts/viewer`, built to `dist/viewer`) is served
//! with the one file beside it, at an origin of its own under the scheme a canvas has; its policy lets it reach nothing
//! else, and it goes nowhere.
//!
//! What a file says comes from agents and repositories. The viewer runs none of it, in a page whose process is in
//! Chromium's sandbox, and only the file asked for is read: by its place on disk, which the page never says.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::json;

use crate::canvases::address::{CANVAS_SCHEME, decode_component, encode_component};
use crate::protocol::{FromHelper, PageId, Purpose, ToHelper};
use crate::web::{Devtools, OpenError, Opening, PageEvent, Web};

/// The host of the viewer's pages, which no canvas's can be: an id of 32 hex digits.
const HOST: &str = "viewer";
/// Where the page has the file.
const FILE: &str = ".file";

/// What the page may do: run the viewer's own code and read the file beside it.
const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self' blob:; \
    style-src 'self' 'unsafe-inline'; font-src 'self' data: blob:; img-src 'self' data: blob:; \
    media-src 'self' blob:; connect-src 'self' data: blob:; base-uri 'none'; form-action 'none'; \
    frame-ancestors 'none'";

/// A file to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Viewed {
    /// Its name, which says what it is shown as.
    pub name: String,
    /// Where it is on this computer.
    pub at: PathBuf,
    /// For a phone's photo, which Chromium draws none of: the JPEG made of it, kept while it is shown.
    pub made: Option<Made>,
    /// For one read as it is played, on another computer, say: its parts, and `at` is nowhere.
    pub parts: Option<Parts>,
}

/// The most of a file read a part at a time that one answer holds.
const PART: u64 = 2 * 1024 * 1024;

/// A file read a part at a time, as its page asks for it: how large it is, and what reads so many of its bytes from one
/// on, none where they can't be had. Called off the window's thread, it waits for them.
#[derive(Clone)]
pub struct Parts {
    pub size: u64,
    pub read: Arc<ReadPart>,
}

/// Reads the bytes from one on, at most so many.
pub type ReadPart = dyn Fn(u64, u64) -> Option<Vec<u8>> + Send + Sync;

impl std::fmt::Debug for Parts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Parts").field("size", &self.size).finish()
    }
}

impl PartialEq for Parts {
    fn eq(&self, other: &Parts) -> bool {
        Arc::ptr_eq(&self.read, &other.read)
    }
}

impl Eq for Parts {}

/// A JPEG made of a photo: where it is, held by whatever keeps it there.
#[derive(Clone)]
pub struct Made {
    pub at: PathBuf,
    pub kept: Arc<dyn std::any::Any + Send + Sync>,
}

impl std::fmt::Debug for Made {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Made").field("at", &self.at).finish()
    }
}

impl PartialEq for Made {
    fn eq(&self, other: &Made) -> bool {
        self.at == other.at
    }
}

impl Eq for Made {}

/// How the app looks and reads now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub dark: bool,
    /// The language's tag.
    pub locale: &'static str,
}

fn origin() -> String {
    format!("{CANVAS_SCHEME}://{HOST}/")
}

/// The page's address for a file.
fn address(viewed: &Viewed, look: Look) -> String {
    let theme = if look.dark { "dark" } else { "light" };
    format!(
        "{}index.html?name={}&theme={theme}&locale={}",
        origin(),
        encode_component(&viewed.name),
        encode_component(look.locale)
    )
}

/// Sets the page's theme as the window's changes. It blocks, so it is called off the window's thread.
pub fn set_dark(devtools: &Devtools, dark: bool) {
    let theme = if dark { "dark" } else { "light" };
    let asked = json!({ "expression": format!("globalThis.altharTheme?.('{theme}')") });
    let _ = devtools.call("Runtime.evaluate", asked, Duration::from_secs(5));
}

/// The answer to one of the page's requests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answered {
    fn bare(status: u16) -> Answered {
        Answered {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }
}

fn type_of(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    match extension.to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        // A film from a Mac or a phone: served as MP4, which it is made as, so Chromium plays it.
        "mov" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        _ => "application/octet-stream",
    }
}

/// The bytes `range` asks for of `size`, both ends counted: `bytes=<from>-<to>`, `bytes=<from>-` or `bytes=-<last>`.
/// `Some(Err(()))` where there are none there; none where it asks for anything else, which gets the whole.
fn part_of(range: &str, size: u64) -> Option<Result<(u64, u64), ()>> {
    let (from, to) = range.strip_prefix("bytes=")?.split_once('-')?;
    let last = size.saturating_sub(1);
    let (from, to) = match (from, to) {
        ("", "") => return None,
        ("", many) => (size.saturating_sub(many.parse().ok()?), last),
        (from, "") => (from.parse().ok()?, last),
        (from, to) => (from.parse().ok()?, to.parse::<u64>().ok()?.min(last)),
    };
    Some(if from > to || from >= size {
        Err(())
    } else {
        Ok((from, to))
    })
}

/// What every answer with a file says of it.
fn headers_of(name: &str, immutable: bool) -> Vec<(String, String)> {
    let header = |name: &str, value: String| (name.to_owned(), value);
    vec![
        header("content-type", type_of(name).to_owned()),
        header("x-content-type-options", "nosniff".into()),
        header("cross-origin-resource-policy", "same-origin".into()),
        header("accept-ranges", "bytes".into()),
        header(
            "cache-control",
            if immutable {
                "max-age=31536000"
            } else {
                "no-store"
            }
            .into(),
        ),
        header("content-security-policy", POLICY.into()),
    ]
}

/// Answers with the part of a file asked for, or the whole where none is: its first bytes, as many as one answer holds,
/// said to run as far as they do. The rest is asked for as the page takes it.
fn read_parts(parts: &Parts, range: Option<&str>, name: &str) -> Answered {
    let size = parts.size;
    let mut headers = headers_of(name, false);
    let mut say = |name: &str, value: String| headers.push((name.to_owned(), value));
    let (status, from, to) = match range.and_then(|range| part_of(range, size)) {
        Some(Err(())) => {
            say("content-range", format!("bytes */{size}"));
            return Answered {
                headers,
                ..Answered::bare(416)
            };
        }
        Some(Ok((from, to))) => {
            say("content-range", format!("bytes {from}-{to}/{size}"));
            (206, from, to)
        }
        None => (200, 0, size.saturating_sub(1)),
    };
    let length = to - from + 1;
    say("content-length", length.to_string());
    let body = (parts.read)(from, length.min(PART)).filter(|body| !body.is_empty());
    let Some(body) = body else {
        return Answered::bare(502);
    };
    Answered {
        status,
        headers,
        body,
    }
}

fn read(path: &Path, range: Option<&str>, name: &str, immutable: bool) -> Answered {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let header = |name: &str, value: String| (name.to_owned(), value);
    let mut headers = headers_of(name, immutable);
    let opened = std::fs::File::open(path)
        .and_then(|file| Ok((file.metadata()?, file)))
        .ok()
        .filter(|(about, _)| about.is_file());
    let Some((about, mut file)) = opened else {
        return Answered::bare(404);
    };
    let size = about.len();
    let part = range.and_then(|range| part_of(range, size));
    let (from, length, status) = match part {
        Some(Ok((from, to))) => {
            headers.push(header("content-range", format!("bytes {from}-{to}/{size}")));
            (from, to - from + 1, 206)
        }
        Some(Err(())) => {
            headers.push(header("content-range", format!("bytes */{size}")));
            return Answered {
                headers,
                ..Answered::bare(416)
            };
        }
        None => (0, size, 200),
    };
    let mut body = Vec::with_capacity(length as usize);
    let read = file
        .seek(SeekFrom::Start(from))
        .and_then(|_| file.take(length).read_to_end(&mut body));
    if read.is_err() {
        return Answered::bare(404);
    }
    headers.push(header("content-length", body.len().to_string()));
    Answered {
        status,
        headers,
        body,
    }
}

/// Answers a request of the page's: a file of the viewer's bundle at `bundle`, or the one it shows.
pub fn serve_viewer(bundle: &Path, viewed: &Viewed, url: &str, range: Option<&str>) -> Answered {
    let path = url
        .strip_prefix(&origin())
        .and_then(|path| path.split(['?', '#']).next())
        .and_then(decode_component);
    match path.as_deref() {
        Some(FILE) => match (&viewed.made, &viewed.parts) {
            (Some(made), _) => read(&made.at, range, "photo.jpg", false),
            (None, Some(parts)) => read_parts(parts, range, &viewed.name),
            (None, None) => read(&viewed.at, range, &viewed.name, false),
        },
        // A name in the bundle, never a way out of it.
        Some(path)
            if !path.is_empty()
                && path.split('/').all(|part| {
                    !matches!(part, "" | "." | "..") && !part.contains(['\\', ':', '\0'])
                }) =>
        {
            read(&bundle.join(path), range, path, path.starts_with("assets/"))
        }
        _ => Answered::bare(404),
    }
}

/// Opens a file in the viewer at `bundle` (`dist/viewer`); `hear` gets its frames and lines, its requests answered.
pub fn open(
    web: &Web,
    bundle: PathBuf,
    viewed: Viewed,
    look: Look,
    (width, height): (u32, u32),
    hear: impl Fn(PageEvent) + Send + Sync + 'static,
) -> Result<PageId, OpenError> {
    let answering = web.clone();
    let (url, held) = (address(&viewed, look), Arc::new((bundle, viewed)));
    web.open(
        Opening {
            url,
            width,
            height,
            scale: 1.0,
            purpose: Purpose::Canvas,
            profile: None,
            listening: Vec::new(),
            // It stays where it is; a web address it opens goes to the person's browser, through the window.
            allowed: vec![origin()],
        },
        move |event| {
            let PageEvent::Said(FromHelper::Request {
                request,
                url,
                range,
                ..
            }) = &event
            else {
                return hear(event);
            };
            let (request, url, range) = (*request, url.clone(), range.clone());
            let (web, held) = (answering.clone(), held.clone());
            // Off the thread that hears the helper: a large file takes a moment to read.
            let answer = move || {
                let (bundle, viewed) = &*held;
                let answer = serve_viewer(bundle, viewed, &url, range.as_deref());
                web.send(ToHelper::Respond {
                    request,
                    status: answer.status,
                    headers: answer.headers,
                    body: base64::engine::general_purpose::STANDARD.encode(&answer.body),
                });
            };
            let named = std::thread::Builder::new().name("web-viewer".into());
            let _ = named.spawn(answer);
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown() -> (tempfile::TempDir, Viewed) {
        let folder = tempfile::tempdir().unwrap();
        let bundle = folder.path().join("viewer");
        std::fs::create_dir_all(bundle.join("assets")).unwrap();
        std::fs::write(bundle.join("index.html"), "<!doctype html>").unwrap();
        std::fs::write(bundle.join("assets/a.js"), "1").unwrap();
        std::fs::write(folder.path().join("secret"), "no").unwrap();
        let at = folder.path().join("0a1b");
        std::fs::write(&at, "0123456789").unwrap();
        let name = "Q3 report.pdf".to_owned();
        (
            folder,
            Viewed {
                name,
                at,
                made: None,
                parts: None,
            },
        )
    }

    fn header(answer: &Answered, name: &str) -> Option<String> {
        let found = answer.headers.iter().find(|(key, _)| key == name);
        found.map(|(_, value)| value.clone())
    }

    #[test]
    fn a_file_read_as_it_plays_is_answered_a_part_at_a_time() {
        let bytes: Vec<u8> = (0..PART as usize * 2 + 10).map(|at| at as u8).collect();
        let (size, held) = (bytes.len() as u64, bytes.clone());
        let read = Arc::new(move |from: u64, most: u64| {
            let to = (from + most).min(held.len() as u64);
            held.get(from as usize..to as usize).map(<[u8]>::to_vec)
        });
        let parts = Parts { size, read };
        // Asked for all that follows, it gives as much as one answer holds, and says which.
        let first = read_parts(&parts, Some("bytes=5-"), "film.mov");
        assert_eq!((first.status, first.body.len() as u64), (206, PART));
        let said = format!("bytes 5-{}/{size}", size - 1);
        assert_eq!(header(&first, "content-range"), Some(said));
        let length = Some((size - 5).to_string());
        assert_eq!(header(&first, "content-length"), length);
        assert_eq!(header(&first, "content-type"), Some("video/mp4".into()));
        let last = read_parts(&parts, Some("bytes=-3"), "film.mov");
        assert_eq!(
            (last.status, &last.body[..]),
            (206, &bytes[bytes.len() - 3..])
        );
        let past = read_parts(&parts, Some(&format!("bytes={size}-")), "film.mov");
        assert_eq!(past.status, 416);
        let whole = read_parts(&parts, None, "film.mov");
        assert_eq!((whole.status, whole.body.len() as u64), (200, PART));
        assert_eq!(header(&whole, "content-length"), Some(size.to_string()));
        let away = Parts {
            size,
            read: Arc::new(|_, _| None),
        };
        assert_eq!(read_parts(&away, Some("bytes=0-"), "film.mov").status, 502);
    }

    #[test]
    fn serves_the_viewer_and_the_one_file_beside_it() {
        let (folder, viewed) = shown();
        let bundle = folder.path().join("viewer");
        let look = Look {
            dark: true,
            locale: "en",
        };
        let page = address(&viewed, look);
        assert_eq!(
            page,
            "althar-canvas://viewer/index.html?name=Q3%20report.pdf&theme=dark&locale=en"
        );
        let answer = serve_viewer(&bundle, &viewed, &page, None);
        assert_eq!(answer.status, 200);
        assert_eq!(
            header(&answer, "content-type").as_deref(),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(
            header(&answer, "content-security-policy").as_deref(),
            Some(POLICY)
        );
        let of = |path: &str| {
            serve_viewer(
                &bundle,
                &viewed,
                &format!("althar-canvas://viewer/{path}"),
                None,
            )
        };
        assert_eq!(of("assets/a.js").body, b"1");
        assert_eq!(of(".file").body, b"0123456789");
        for not in [
            "",
            "none.js",
            "assets",
            "../secret",
            "%2e%2e/secret",
            "assets/..%2f..%2fsecret",
            "/etc/passwd",
            "c:%5csecret",
        ] {
            assert_eq!(of(not).status, 404, "{not}");
        }
        let other = "althar-canvas://c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3/index.html";
        assert_eq!(serve_viewer(&bundle, &viewed, other, None).status, 404);
    }

    #[test]
    fn serves_a_part_of_the_file_as_a_pdf_is_read() {
        let (folder, viewed) = shown();
        let of = |range| {
            serve_viewer(
                folder.path(),
                &viewed,
                "althar-canvas://viewer/.file",
                Some(range),
            )
        };
        for (range, body, says) in [
            ("bytes=2-4", "234", "bytes 2-4/10"),
            ("bytes=7-", "789", "bytes 7-9/10"),
            ("bytes=-3", "789", "bytes 7-9/10"),
            ("bytes=8-99", "89", "bytes 8-9/10"),
        ] {
            let answer = of(range);
            assert_eq!((answer.status, &answer.body[..]), (206, body.as_bytes()));
            assert_eq!(header(&answer, "content-range").as_deref(), Some(says));
        }
        let past = of("bytes=10-12");
        assert_eq!(past.status, 416);
        assert_eq!(
            header(&past, "content-range").as_deref(),
            Some("bytes */10")
        );
        assert_eq!(of("lines=1-2").status, 200);
    }
}
