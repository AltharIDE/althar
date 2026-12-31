//! What an agent sees of a canvas it draws (ADR-104; packages/runtime/src/store/artifacts/canvasLook.ts), without a browser of
//! its own: a board, or an HTML canvas's page, drawn by the app's own window for screenshots, headless, at the board's size.
//! Its files, a copy in the agent's folder as it stands or a published version, are served for that one picture on this
//! computer's loopback, under a path no one can guess, with Althar's tokens at `.althar/tokens.css` as the canvas view serves
//! them, and nothing listens once the picture is taken.

use std::collections::HashMap;
use std::convert::Infallible;
use std::io;
use std::net::Ipv4Addr;
use std::sync::LazyLock;

use althar_kit::js::encode_uri_component;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_store::artifacts::text_of;
use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesUnordered;
use http_body_util::Full;
use hyper::body::{Bytes, Incoming};
use hyper::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;

use super::boards::{BOARDS_ENTRY, Board, Boards, read_boards};
use super::files::CopyFile;
use super::kinds::{is_file_entry, kind_of, media_type_of};
use super::random_id;

/// A page's size where the agent names none.
const VIEWPORT: (f64, f64) = (1280.0, 800.0);

/// The largest picture a look gives back: a board larger than this is still laid out at its own size, as the person sees it,
/// and its picture scaled down to fit, whole.
pub const FIT: (f64, f64) = (3840.0, 8000.0);

/// A picture the app took, a PNG in base64, and its size.
#[derive(Clone, Debug, PartialEq)]
pub struct Taken {
    pub png: String,
    pub width: f64,
    pub height: f64,
}

/// The app's window for screenshots: it draws a page it is told of (`Shot`, packages/runtime/src/store/instance/config.ts), or
/// says why it can't, in words for the agent.
pub trait Draws: Send + Sync {
    fn draw(&self, shot: Json) -> BoxFuture<'_, Result<Taken, String>>;
}

/// What an agent asks to see.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    pub page: Option<String>,
    pub board: Option<String>,
    pub file: Option<String>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub full_page: bool,
}

/// What a look draws: a file of the canvas at a size, and what to say of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub file: String,
    pub width: f64,
    pub height: f64,
    pub full_page: bool,
    /// The board drawn, where it is a canvas of boards: its page and name.
    pub board: Option<(String, String)>,
    /// The boards it could draw instead, in words, where it is one.
    pub others: Option<String>,
}

fn listed(boards: &Boards) -> String {
    let board = |board: &Board| format!("{} ({}×{})", board.name, board.width, board.height);
    let pages = boards.pages.iter().map(|page| {
        let boards: Vec<String> = page.boards.iter().map(board).collect();
        format!("{}: {}", page.name, boards.join(", "))
    });
    pages.collect::<Vec<_>>().join("; ")
}

/// Which file of a canvas a look draws and at what size, from what the agent asked: a board of a canvas of boards (by its
/// name, and its page's where two pages have one by that name; the first board where it names none), else the entry or the
/// file asked, at the size asked or a screenshot's own. Words for the agent where it can't.
pub fn drawn_of(files: &[CopyFile], entry: Option<&str>, asked: &Asked) -> Result<Drawn, String> {
    let there = |path: &str| files.iter().find(|file| file.path == path);
    let sized = |file: &str, (width, height): (f64, f64)| Drawn {
        file: file.to_owned(),
        width: asked.width.unwrap_or(width),
        height: asked.height.unwrap_or(height),
        full_page: asked.full_page,
        board: None,
        others: None,
    };
    if let Some(file) = &asked.file {
        return match there(file) {
            Some(_) => Ok(sized(file, VIEWPORT)),
            None => Err(format!("{file} isn’t in the canvas.")),
        };
    }
    let boards = there(BOARDS_ENTRY).map(|_| BOARDS_ENTRY);
    let Some(first) = entry.or(boards) else {
        return Err("Say which file to draw, with file, such as index.html: the canvas has no canvas.json, index.html or entry to go by.".to_owned());
    };
    let kind = kind_of(first);
    if kind == Some("boards") {
        let words = there(first).map_or(String::new(), |file| text_of(file.bytes.clone()));
        let boards = read_boards(&words, |path| there(path).is_some());
        let boards = boards.map_err(|why| format!("{first} can’t be drawn: {why}"))?;
        return board_of(&boards, asked).map(|(page, board)| Drawn {
            board: Some((page.to_owned(), board.name.clone())),
            others: Some(listed(&boards)),
            ..sized(&board.file, (board.width, board.height))
        });
    }
    let words = match kind {
        Some("markdown") => Some("Markdown"),
        Some("mermaid") => Some("a Mermaid diagram"),
        _ => None,
    };
    if let Some(words) = words {
        return Err(format!(
            "{first} is {words}, which Althar's window draws itself; read its words instead, or name an .html, .svg or picture file of the canvas with file."
        ));
    }
    if there(first).is_none() {
        return Err(format!("{first} isn’t in the canvas."));
    }
    if is_file_entry(first) {
        return Err(format!(
            "Althar's window shows {first} in a viewer of its own, which canvas_look doesn't draw; read the file itself, or name an .html, .svg or picture file of the canvas with file."
        ));
    }
    Ok(sized(first, VIEWPORT))
}

/// The board an agent means, with its page's name.
fn board_of<'a>(boards: &'a Boards, asked: &Asked) -> Result<(&'a str, &'a Board), String> {
    let others = || format!("Its pages and boards: {}.", listed(boards));
    let pages = boards.pages.iter();
    let pages = pages.filter(|page| asked.page.as_ref().is_none_or(|named| page.name == *named));
    let all = pages.flat_map(|page| page.boards.iter().map(|board| (page.name.as_str(), board)));
    let all: Vec<(&str, &Board)> = all.collect();
    if let Some(page) = asked.page.as_ref().filter(|_| all.is_empty()) {
        return Err(format!("No page is called {page}. {}", others()));
    }
    let Some(name) = &asked.board else {
        return all.first().copied().ok_or_else(others);
    };
    let named: Vec<_> = all
        .iter()
        .filter(|(_, board)| board.name == *name)
        .collect();
    match named.as_slice() {
        [one] => Ok(**one),
        [] => {
            let on = (asked.page.as_ref()).map_or(String::new(), |page| format!(" on {page}"));
            Err(format!("No board is called {name}{on}. {}", others()))
        }
        several => Err(format!(
            "{} pages have a board called {name}: say which with page. {}",
            several.len(),
            others()
        )),
    }
}

/// Where Althar's tokens are, as the canvas view serves them.
const TOKENS: &str = ".althar/tokens.css";

/// The kit's tokens as a canvas reads them, light, with its dark set where the scheme is dark (`canvasTokens`,
/// apps/desktop/src/main/canvases/tokens.ts).
static TOKENS_CSS: LazyLock<String> = LazyLock::new(|| {
    let light = include_str!("../../../../../../packages/ui/src/styles/tokens.css");
    let dark = include_str!("../../../../../../packages/ui/src/styles/dark.css");
    let dark = dark.replace(":root[data-theme='dark']", ":root");
    format!("{light}\n@media (prefers-color-scheme: dark) {{\n{dark}\n}}\n")
});

/// A path asked of the server, under its secret, as a path in the canvas, decoded; none where it is none or climbs out.
pub fn path_asked(url: &str, secret: &str) -> Option<String> {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let path = path.trim_start_matches('/').strip_prefix(secret)?;
    let inside = match path {
        "" => "",
        path => path.strip_prefix('/')?,
    };
    let inside = decoded(inside)?;
    (!inside.split('/').any(|part| part == "..")).then_some(inside)
}

/// `decodeURIComponent`: none where it isn't written so.
fn decoded(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let (high, low) = (hex(rest.next()?)?, hex(rest.next()?)?);
        bytes.push(high << 4 | low);
    }
    String::from_utf8(bytes).ok()
}

fn hex(digit: u8) -> Option<u8> {
    let digit = char::from(digit).to_digit(16)?;
    u8::try_from(digit).ok()
}

/// The file a path names, as the canvas view resolves it: the entry for the canvas's root, the file itself, else a folder's
/// index, with or without its slash.
pub fn file_at(there: impl Fn(&str) -> bool, path: &str, entry: Option<&str>) -> Option<String> {
    if path.is_empty() {
        return entry.filter(|entry| there(entry)).map(str::to_owned);
    }
    if there(path) {
        return Some(path.to_owned());
    }
    let index = match path.ends_with('/') {
        true => format!("{path}index.html"),
        false => format!("{path}/index.html"),
    };
    there(&index).then_some(index)
}

/// A canvas's files as they are served for one picture.
struct Serving {
    files: HashMap<String, Bytes>,
    entry: Option<String>,
    secret: String,
}

impl Serving {
    /// Only GET and HEAD, only the files given and Althar's tokens, each with its type, never cached.
    fn answer(&self, request: &Request<Incoming>) -> Response<Full<Bytes>> {
        let reads = matches!(*request.method(), Method::GET | Method::HEAD);
        let asked = request.uri().path_and_query();
        let asked = asked.filter(|_| reads).map_or("", |asked| asked.as_str());
        let found = path_asked(asked, &self.secret).and_then(|path| {
            if path == TOKENS {
                let css = Bytes::from_static(TOKENS_CSS.as_bytes());
                return Some(("text/css; charset=utf-8", css));
            }
            let there = |path: &str| self.files.contains_key(path);
            let path = file_at(there, &path, self.entry.as_deref())?;
            Some((media_type_of(&path), self.files.get(&path)?.clone()))
        });
        let answer = Response::builder().header(CACHE_CONTROL, "no-store");
        let answer = match found {
            None => answer.status(StatusCode::NOT_FOUND).body(Full::default()),
            Some((media_type, bytes)) => {
                let length = bytes.len();
                let body = match *request.method() == Method::HEAD {
                    true => Bytes::new(),
                    false => bytes,
                };
                answer
                    .header(CONTENT_TYPE, media_type)
                    .header(CONTENT_LENGTH, length)
                    .header(X_CONTENT_TYPE_OPTIONS, "nosniff")
                    .body(Full::new(body))
            }
        };
        answer.unwrap_or_default()
    }

    async fn serve(&self, listener: &TcpListener) -> Infallible {
        let mut connections = FuturesUnordered::new();
        loop {
            tokio::select! {
                let_in = listener.accept() => match let_in {
                    Ok((socket, _)) => {
                        let answers = service_fn(async |request| Ok::<_, Infallible>(self.answer(&request)));
                        connections.push(http1::Builder::new().serve_connection(TokioIo::new(socket), answers));
                    }
                    Err(error) => {
                        tracing::warn!(%error, "A canvas's picture couldn't be let in to its files");
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    }
                },
                // A page that closed, or broke off: the picture is taken of what it had.
                Some(_) = connections.next() => {}
            }
        }
    }
}

/// Draws what a look is of: its canvas's files served for as long as the app draws it, and no longer.
pub async fn look(
    draws: &dyn Draws,
    files: Vec<CopyFile>,
    entry: Option<String>,
    drawn: &Drawn,
) -> Result<Taken, String> {
    let begun = async {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        Ok::<_, io::Error>((listener, port, random_id()?.replace('-', "")))
    };
    let (listener, port, secret) = begun
        .await
        .map_err(|error| format!("Althar couldn’t serve the canvas to draw it: {error}"))?;
    let parts: Vec<String> = drawn.file.split('/').map(encode_uri_component).collect();
    let shot = fields! {
        "url" => format!("http://127.0.0.1:{port}/{secret}/{}", parts.join("/")),
        "width" => drawn.width,
        "height" => drawn.height,
        "fullPage" => drawn.full_page,
        "selector" => Json::Null,
        "origins" => Json::List(Vec::new()),
        "canvas" => true,
        "fit" => fields! { "width" => FIT.0, "height" => FIT.1 },
    };
    let serving = Serving {
        files: (files.into_iter())
            .map(|file| (file.path, Bytes::from(file.bytes)))
            .collect(),
        entry,
        secret,
    };
    tokio::select! {
        taken = draws.draw(shot) => taken,
        never = serving.serve(&listener) => match never {},
    }
}
