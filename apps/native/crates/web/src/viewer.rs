//! A file in the desktop's own viewer (`@althar/ui/files`), drawn by the helper: PDF, Office files, notebooks, tables,
//! films and sounds, read as Electron's window reads them. Its page (`scripts/viewer`, built to `dist/viewer`) is served
//! with the one file beside it, at an origin of its own under the scheme a canvas has; its policy lets it reach nothing
//! else, and it goes nowhere.
//!
//! What a file says comes from agents and repositories. The viewer runs none of it, in a page whose process is in
//! Chromium's sandbox, and only the file asked for is read: by its place on disk, which the page never says.

use std::io::{self, Read as _, Seek as _, SeekFrom};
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

/// What the page opens to ask for the file in its own app.
const APP: &str = ".app";

/// What the page may do: run the viewer's own code and read the file beside it.
const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self' blob:; \
    style-src 'self' 'unsafe-inline'; font-src 'self' data: blob:; img-src 'self' data: blob:; \
    media-src 'self' blob:; connect-src 'self' data: blob:; base-uri 'none'; form-action 'none'; \
    frame-ancestors 'none'";

/// Reads so many bytes of a file from a place in it: fewer where a piece ends sooner, and none only past the end.
pub type ReadPiece = Arc<dyn Fn(u64, u64) -> io::Result<Vec<u8>> + Send + Sync>;

/// Where a file's bytes are.
#[derive(Clone)]
pub enum Bytes {
    /// On this computer.
    At(PathBuf),
    /// Elsewhere, read as the page wants them.
    Pieces { size: u64, read: ReadPiece },
}

/// A file to show.
#[derive(Clone)]
pub struct Viewed {
    /// Its name, which says what it is shown as.
    pub name: String,
    pub bytes: Bytes,
    /// Its kind has an app on this computer, which the page offers where it can't show it ([`asks_for_its_app`]).
    pub own_app: bool,
    /// For a phone's photo, which Chromium draws none of: the JPEG made of it, kept while it is shown.
    pub made: Option<Made>,
}

/// A JPEG made of a photo: where it is, held by whatever keeps it there.
#[derive(Clone)]
pub struct Made {
    pub at: PathBuf,
    pub kept: Arc<dyn std::any::Any + Send + Sync>,
}

/// The most of a file given at once: the helper asks for the next as the page reads it, so a long video plays from where
/// the person is and none is held whole.
const GIVEN: u64 = 2 * 1024 * 1024;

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
    let app = if viewed.own_app { "&app=1" } else { "" };
    format!(
        "{}index.html?name={}&theme={theme}&locale={}{app}",
        origin(),
        encode_component(&viewed.name),
        encode_component(look.locale)
    )
}

/// Whether the person asked, on the page, for its file in its own app.
pub fn asks_for_its_app(event: &PageEvent) -> bool {
    let PageEvent::Said(FromHelper::Popup { url, .. }) = event else {
        return false;
    };
    url.strip_prefix(&origin()) == Some(APP)
}

/// Sets the page's theme as the window's changes. It blocks, so it is called off the window's thread.
pub fn set_dark(devtools: &Devtools, dark: bool) {
    let theme = if dark { "dark" } else { "light" };
    let asked = json!({ "expression": format!("globalThis.altharTheme?.('{theme}')") });
    let _ = devtools.call("Runtime.evaluate", asked, Duration::from_secs(5));
}

/// Opens Find on the page, for the window's find key. It blocks, so it is called off the window's thread.
pub fn find(devtools: &Devtools) {
    let asked = json!({ "expression": "globalThis.altharFind?.()" });
    let _ = devtools.call("Runtime.evaluate", asked, Duration::from_secs(5));
}

/// The answer to one of the page's requests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    /// The body, or the start of one longer than is given at once.
    pub body: Vec<u8>,
    /// How long the body is.
    pub length: u64,
}

impl Answered {
    fn bare(status: u16) -> Answered {
        Answered {
            status,
            headers: Vec::new(),
            body: Vec::new(),
            length: 0,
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
        // A QuickTime movie holds what an MP4 does, and Chromium plays it under that name alone.
        "mp4" | "m4v" | "mov" => "video/mp4",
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

/// A file on this computer, as its bytes are read; none where there is none.
fn on_disk(path: &Path) -> Option<(u64, ReadPiece)> {
    let file = std::fs::File::open(path).ok()?;
    let about = file.metadata().ok().filter(|about| about.is_file())?;
    let read = move |from: u64, length: u64| {
        let mut file = &file;
        file.seek(SeekFrom::Start(from))?;
        let mut body = Vec::new();
        file.take(length).read_to_end(&mut body)?;
        Ok(body)
    };
    Some((about.len(), Arc::new(read)))
}

/// Why a file's bytes didn't come, as a status the viewer says in words: not there, too large to read, or not to be
/// reached.
fn status_of(error: &io::Error) -> u16 {
    match error.kind() {
        io::ErrorKind::NotFound => 404,
        io::ErrorKind::FileTooLarge => 413,
        _ => 502,
    }
}

/// A part of a file from a place in it, no more than is given at once.
fn given(read: &ReadPiece, from: u64, length: u64) -> io::Result<Vec<u8>> {
    let length = length.min(GIVEN);
    let mut body = Vec::new();
    while (body.len() as u64) < length {
        let had = body.len() as u64;
        let piece = read(from + had, length - had)?;
        if piece.is_empty() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        body.extend(piece);
    }
    body.truncate(length as usize);
    Ok(body)
}

/// `size` bytes answered as `range` asks for them.
fn answer(
    size: u64,
    read: &ReadPiece,
    range: Option<&str>,
    name: &str,
    immutable: bool,
) -> Answered {
    let header = |name: &str, value: String| (name.to_owned(), value);
    let mut headers = vec![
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
    ];
    let (from, length, status) = match range.and_then(|range| part_of(range, size)) {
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
    let body = match given(read, from, length) {
        Ok(body) => body,
        Err(error) => return Answered::bare(status_of(&error)),
    };
    headers.push(header("content-length", length.to_string()));
    Answered {
        status,
        headers,
        body,
        length,
    }
}

/// What a request of the page's asks for.
struct Wanted {
    size: u64,
    read: ReadPiece,
    /// Its name, which says what it is.
    name: String,
    /// It never changes: a file of the bundle's, named by what it holds.
    immutable: bool,
}

/// A file of the viewer's bundle at `bundle`, or the one it shows; none for anything else.
fn wanted(bundle: &Path, viewed: &Viewed, url: &str) -> Option<Wanted> {
    let path = url
        .strip_prefix(&origin())
        .and_then(|path| path.split(['?', '#']).next())
        .and_then(decode_component)?;
    if path == FILE {
        let (name, (size, read)) = match (&viewed.made, &viewed.bytes) {
            (Some(made), _) => ("photo.jpg", on_disk(&made.at)?),
            (None, Bytes::At(at)) => (viewed.name.as_str(), on_disk(at)?),
            (None, Bytes::Pieces { size, read }) => (viewed.name.as_str(), (*size, read.clone())),
        };
        return Some(Wanted {
            size,
            read,
            name: name.to_owned(),
            immutable: false,
        });
    }
    // A name in the bundle, never a way out of it.
    let within = !path.is_empty()
        && path
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && !part.contains(['\\', ':', '\0']));
    let (size, read) = within.then(|| on_disk(&bundle.join(&path)))??;
    Some(Wanted {
        size,
        read,
        immutable: path.starts_with("assets/"),
        name: path,
    })
}

/// Answers a request of the page's: a file of the viewer's bundle at `bundle`, or the one it shows.
pub fn serve_viewer(bundle: &Path, viewed: &Viewed, url: &str, range: Option<&str>) -> Answered {
    match wanted(bundle, viewed, url) {
        Some(it) => answer(it.size, &it.read, range, &it.name, it.immutable),
        None => Answered::bare(404),
    }
}

/// The next of an answer given already, from `at` in it; none where it stopped coming.
fn rest_of(
    bundle: &Path,
    viewed: &Viewed,
    url: &str,
    range: Option<&str>,
    at: u64,
) -> Option<Vec<u8>> {
    let it = wanted(bundle, viewed, url)?;
    let (from, end) = match range.and_then(|range| part_of(range, it.size)) {
        Some(Ok((from, to))) => (from, to + 1),
        Some(Err(())) => return None,
        None => (0, it.size),
    };
    let from = from + at;
    given(&it.read, from, end.saturating_sub(from)).ok()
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
            let (request, url, range, at) = match &event {
                PageEvent::Said(FromHelper::Request {
                    request,
                    url,
                    range,
                    ..
                }) => (*request, url.clone(), range.clone(), None),
                PageEvent::Said(FromHelper::More {
                    request,
                    url,
                    range,
                    at,
                    ..
                }) => (*request, url.clone(), range.clone(), Some(*at)),
                _ => return hear(event),
            };
            let (web, held) = (answering.clone(), held.clone());
            // Off the thread that hears the helper: a large file takes a moment to read.
            let answer = move || {
                let (bundle, viewed) = &*held;
                let range = range.as_deref();
                let written = |body: &[u8]| base64::engine::general_purpose::STANDARD.encode(body);
                web.send(match at {
                    None => {
                        let answer = serve_viewer(bundle, viewed, &url, range);
                        ToHelper::Respond {
                            request,
                            status: answer.status,
                            headers: answer.headers,
                            body: written(&answer.body),
                            length: Some(answer.length),
                        }
                    }
                    Some(at) => ToHelper::Rest {
                        request,
                        body: rest_of(bundle, viewed, &url, range, at)
                            .map(|body| written(&body))
                            .unwrap_or_default(),
                    },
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
        let bytes = Bytes::At(at);
        let made = None;
        let own_app = false;
        (
            folder,
            Viewed {
                name,
                bytes,
                own_app,
                made,
            },
        )
    }

    fn header(answer: &Answered, name: &str) -> Option<String> {
        let found = answer.headers.iter().find(|(key, _)| key == name);
        found.map(|(_, value)| value.clone())
    }

    #[test]
    fn serves_a_file_from_elsewhere_a_part_at_a_time_as_the_page_reads_it() {
        let size = 2 * GIVEN + 5;
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let viewed = Viewed {
            name: "demo.mov".to_owned(),
            own_app: false,
            made: None,
            bytes: Bytes::Pieces {
                size,
                read: {
                    let asked = asked.clone();
                    // Never more than a piece at once, as a workspace gives them.
                    Arc::new(move |from, length| {
                        let length = length.min(GIVEN / 2).min(size - from);
                        asked.lock().unwrap().push((from, length));
                        Ok((from..from + length).map(|at| at as u8).collect())
                    })
                },
            },
        };
        let url = format!("{}{FILE}", origin());
        let none = Path::new("none");
        let answer = serve_viewer(none, &viewed, &url, Some("bytes=0-"));
        assert_eq!(answer.status, 206);
        assert_eq!(
            header(&answer, "content-type").as_deref(),
            Some("video/mp4")
        );
        assert_eq!(
            header(&answer, "content-range"),
            Some(format!("bytes 0-{}/{size}", size - 1))
        );
        assert_eq!(header(&answer, "content-length"), Some(size.to_string()));
        assert_eq!((answer.length, answer.body.len() as u64), (size, GIVEN));
        let halves = [(0, GIVEN / 2), (GIVEN / 2, GIVEN / 2)];
        assert_eq!(std::mem::take(&mut *asked.lock().unwrap()), halves);
        // The rest, as it is read.
        let rest =
            |range, at| rest_of(none, &viewed, &url, range, at).map(|body| body.len() as u64);
        assert_eq!(rest(Some("bytes=0-"), GIVEN), Some(GIVEN));
        assert_eq!(rest(Some("bytes=0-"), 2 * GIVEN), Some(5));
        asked.lock().unwrap().clear();
        // From where the person is, nothing before it read.
        let near_end = format!("bytes={}-", size - 3);
        let answer = serve_viewer(none, &viewed, &url, Some(&near_end));
        assert_eq!((answer.length, answer.body.len()), (3, 3));
        assert_eq!(*asked.lock().unwrap(), [(size - 3, 3)]);
        // One that doesn't come says why, and one that stops coming ends.
        for (kind, status) in [
            (io::ErrorKind::NotFound, 404),
            (io::ErrorKind::FileTooLarge, 413),
            (io::ErrorKind::BrokenPipe, 502),
        ] {
            let gone = Viewed {
                name: "demo.mov".to_owned(),
                own_app: false,
                made: None,
                bytes: Bytes::Pieces {
                    size,
                    read: Arc::new(move |_, _| Err(kind.into())),
                },
            };
            assert_eq!(serve_viewer(none, &gone, &url, None).status, status);
            assert_eq!(rest_of(none, &gone, &url, None, GIVEN), None);
        }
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
        let has_app = Viewed {
            own_app: true,
            ..viewed.clone()
        };
        assert_eq!(address(&has_app, look), format!("{page}&app=1"));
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
    fn hears_a_file_asked_for_in_its_own_app_and_no_other_address() {
        let opened = |url: &str| {
            asks_for_its_app(&PageEvent::Said(FromHelper::Popup {
                page: 1,
                url: url.to_owned(),
            }))
        };
        assert!(opened("althar-canvas://viewer/.app"));
        for other in ["https://althar.test/.app", "althar-canvas://viewer/.app/x"] {
            assert!(!opened(other), "{other}");
        }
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
