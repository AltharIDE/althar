//! A run on a worker at an address of its own on this computer (ADR-100; `workerPreviewLoopback.ts`): a loopback origin
//! that answers only a request carrying its secret, and passes each on to the run through the workspace's connection
//! ([`Worker`]), a page's requests over at most two sockets kept for the next, a WebSocket over one of its own. What the
//! app sets for its own host (redirects, cookies) is kept on this one, and one that sends the page elsewhere is said
//! rather than followed; so is why a run didn't answer.
//!
//! CEF lets nothing be added to a WebSocket's handshake, where Electron could add the secret to it too. So an answer to a
//! request that carried the secret leaves the page a cookie, a second secret that is good for nothing but a WebSocket
//! from this origin (which a browser says, and a page can't), is out of the page's reach, and never goes to the app.
//! Cookies don't tell one port from another: a server of this computer's own that the same pages visit is sent it too.
//!
//! Every request is answered on a connection of its own (`Connection: close`), so one that goes away while it waits is
//! seen to, and lets its socket go.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use althar_words::words;
use url::Url;

/// The header a request carries the tunnel's secret in.
pub const PREVIEW_HEADER: &str = "x-althar-preview-session";
/// How long a run's app may take to start answering a page: a dev server's first build counts, a stalled one doesn't.
const ANSWER_WITHIN: Duration = Duration::from_secs(60);
/// How long a page may take to send a request's head, and between the parts of its body.
const HEAD_WITHIN: Duration = Duration::from_secs(5);
const BODY_WITHIN: Duration = Duration::from_secs(30);
const LONGEST_HEAD: usize = 16 * 1024;
/// How many sockets a page's requests are passed over at once: the runtime admits three for a run, a live reload's
/// WebSocket among them.
const AT_ONCE: usize = 2;
/// How long one is kept for the next request.
const KEPT_FOR: Duration = Duration::from_secs(3);
const MOST_CONNECTIONS: usize = 16;
/// The run's own origin, as its app knows it.
const REMOTE: &str = "http://localhost";
const HOPS: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];
const METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];

/// Why a socket to a run didn't open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenFailed {
    /// Why, in the workspace's words where it answered.
    pub line: Option<String>,
    /// The worker couldn't reach the run's port, which it may in a moment.
    pub unreached: bool,
    /// The workspace answered for its own release: one without the socket calls, older, reads a page whole instead.
    pub answered: bool,
}

/// A page read whole, from a workspace that has no sockets to a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whole {
    pub status: u16,
    pub content_type: String,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

/// A socket to a run on a worker; closing it ends both its ways.
pub struct WorkerSocket {
    pub read: Box<dyn Read + Send>,
    pub write: Box<dyn Write + Send>,
    pub close: Arc<dyn Fn() + Send + Sync>,
}

/// The run on its worker, as the workspace's connection reaches it. Asked on the tunnel's own threads.
pub trait Worker: Send + Sync {
    fn open(&self) -> Result<WorkerSocket, OpenFailed>;
    /// Reads a page whole, for a workspace without the socket calls; `None` where there is no such way.
    fn whole(&self, path: &str, method: &str) -> Option<Result<Whole, OpenFailed>>;
}

/// The address a run on a worker has on this computer; it closes as this is dropped.
pub struct Loopback {
    /// `http://127.0.0.1:<port>`.
    pub origin: String,
    pub host: String,
    pub secret: String,
    held: Arc<Held>,
}

type Close = Arc<dyn Fn() + Send + Sync>;

struct Held {
    worker: Arc<dyn Worker>,
    origin: String,
    host: String,
    secret: String,
    /// The cookie a WebSocket's handshake is known by: its name, and its own secret.
    joins: (String, String),
    answer_within: Duration,
    gone: AtomicBool,
    next: AtomicU64,
    /// What to close as the tunnel does: each connection of the page's, and each socket to the worker.
    open: Mutex<HashMap<u64, Close>>,
    sockets: Mutex<Sockets>,
    freed: Condvar,
}

/// The sockets a page's requests are passed over.
#[derive(Default)]
struct Sockets {
    /// Passing one on, or being opened for one.
    busy: usize,
    /// Kept for the next, the one used last at the end.
    idle: Vec<Kept>,
}

/// A socket to the worker a request may be passed over.
struct Kept {
    id: u64,
    read: BufReader<Box<dyn Read + Send>>,
    write: Box<dyn Write + Send>,
    close: Close,
    /// Another request was passed over it already.
    used: bool,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Headers in their order, their names lowercase.
type Headers = Vec<(String, String)>;

fn header<'a>(headers: &'a Headers, name: &str) -> Option<&'a str> {
    (headers.iter())
        .find(|(one, _)| one == name)
        .map(|(_, value)| value.as_str())
}

/// A header's values as a list (`Connection: keep-alive, Upgrade`).
fn listed(headers: &Headers, name: &str) -> Vec<String> {
    (headers.iter())
        .filter(|(one, _)| one == name)
        .flat_map(|(_, value)| value.split(','))
        .map(|one| one.trim().to_ascii_lowercase())
        .collect()
}

/// The headers passed on: not those of the hop, nor the secret.
fn headers_for(headers: &Headers, skip: &[&str]) -> Headers {
    let connection = listed(headers, "connection");
    (headers.iter())
        .filter(|(name, _)| {
            !HOPS.contains(&name.as_str())
                && !skip.contains(&name.as_str())
                && !connection.contains(name)
                && name != PREVIEW_HEADER
        })
        .cloned()
        .collect()
}

/// Where a redirect of the app's goes on the tunnel's origin; `None` off the run's own.
fn link_for(value: &str, origin: &str) -> Option<String> {
    let link = Url::parse(REMOTE).ok()?.join(value).ok()?;
    let own = matches!(link.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if link.scheme() != "http" || !own || !link.username().is_empty() || link.password().is_some() {
        return None;
    }
    let mut to = format!("{origin}{}", link.path());
    if let Some(query) = link.query() {
        to.push('?');
        to.push_str(query);
    }
    if let Some(fragment) = link.fragment() {
        to.push('#');
        to.push_str(fragment);
    }
    Some(to)
}

/// A redirect the preview won't follow, off the run's own origin: said, rather than an empty page.
fn leaving(status: u16, sent: Option<&str>, kept: Option<&str>) -> Option<String> {
    let sent = sent.filter(|_| kept.is_none() && (300..400).contains(&status))?;
    let at = Url::parse(REMOTE).ok()?.join(sent).ok();
    let host = at
        .as_ref()
        .and_then(|url| {
            let host = url.host_str()?;
            Some(match url.port() {
                Some(port) => format!("{host}:{port}"),
                None => host.to_owned(),
            })
        })
        .unwrap_or_default();
    Some(words().main.app.preview.sent_elsewhere(&host))
}

/// A cookie kept on the tunnel's own host: without the domain the app gave it.
fn cookie_for(cookie: &str) -> String {
    let mut parts = cookie.split(';');
    let mut kept = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let name = part.split('=').next().unwrap_or_default().trim();
        if !(part.contains('=') && name.eq_ignore_ascii_case("domain")) {
            kept.push(';');
            kept.push_str(part);
        }
    }
    kept
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' | '<' | '>' | '"' | '\'' => out.push_str(&format!("&#{};", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// A page of one line, in place of a blank one, saying why the preview didn't open.
pub fn reason_page(line: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title><style>\
         html{{color-scheme:light dark}}body{{margin:0;min-height:100vh;display:grid;place-items:center;\
         font:14px/1.5 system-ui,-apple-system,sans-serif;color:CanvasText;background:Canvas}}\
         p{{max-width:32rem;margin:24px;text-align:center;opacity:.75}}</style></head>\
         <body><p>{}</p></body></html>",
        escaped(words().main.app.preview.title),
        escaped(line)
    )
}

/// The head of a request or a response, and its first line's parts.
struct Head {
    /// A request's method and path; a response's status is its first alone.
    first: (String, String),
    headers: Headers,
    /// HTTP/1.1, whose connection stays open unless it says otherwise.
    keeps: bool,
}

/// Reads a head, a byte past it left in `from`; `None` where it isn't one, or is too long.
fn read_head(from: &mut impl BufRead, request: bool) -> io::Result<Option<Head>> {
    let mut head = Vec::new();
    loop {
        let had = head.len();
        let left = (LONGEST_HEAD + 1).saturating_sub(had);
        let read = from
            .by_ref()
            .take(left as u64)
            .read_until(b'\n', &mut head)?;
        if read == 0 {
            return if had == 0 {
                Err(io::ErrorKind::UnexpectedEof.into())
            } else {
                Ok(None)
            };
        }
        if head.len() > LONGEST_HEAD {
            return Ok(None);
        }
        // A blank line ends it; one before it begins is passed over.
        if head[had..] == *b"\r\n" || head[had..] == *b"\n" {
            if had == 0 {
                head.clear();
                continue;
            }
            break;
        }
    }
    let mut parsed = [httparse::EMPTY_HEADER; 128];
    let text = |bytes: &[u8]| bytes.iter().map(|&byte| byte as char).collect::<String>();
    let of = |headers: &[httparse::Header<'_>]| -> Headers {
        (headers.iter())
            .map(|one| (one.name.to_ascii_lowercase(), text(one.value)))
            .collect()
    };
    Ok(if request {
        let mut asked = httparse::Request::new(&mut parsed);
        match asked.parse(&head) {
            Ok(httparse::Status::Complete(_)) => Some(Head {
                first: (
                    asked.method.unwrap_or_default().to_owned(),
                    asked.path.unwrap_or_default().to_owned(),
                ),
                keeps: asked.version == Some(1),
                headers: of(asked.headers),
            }),
            _ => None,
        }
    } else {
        let mut said = httparse::Response::new(&mut parsed);
        match said.parse(&head) {
            Ok(httparse::Status::Complete(_)) => Some(Head {
                first: (said.code.unwrap_or(502).to_string(), String::new()),
                keeps: said.version == Some(1),
                headers: of(said.headers),
            }),
            _ => None,
        }
    })
}

/// Headers are bytes a character each, as they were read.
fn write_line(to: &mut Vec<u8>, line: &str) {
    to.extend(line.chars().map(|c| c as u8));
    to.extend_from_slice(b"\r\n");
}

fn head_of(first: &str, headers: &Headers) -> Vec<u8> {
    let mut out = Vec::new();
    write_line(&mut out, first);
    for (name, value) in headers {
        write_line(&mut out, &format!("{name}: {value}"));
    }
    out.extend_from_slice(b"\r\n");
    out
}

/// How a body's end is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Body {
    None,
    Length(u64),
    Chunked,
    /// The connection's end.
    ToEnd,
}

fn body_of(headers: &Headers, else_to_end: bool) -> Option<Body> {
    if listed(headers, "transfer-encoding")
        .last()
        .is_some_and(|last| last == "chunked")
    {
        return Some(Body::Chunked);
    }
    let lengths: Vec<&str> = (headers.iter())
        .filter(|(name, _)| name == "content-length")
        .map(|(_, value)| value.trim())
        .collect();
    match lengths.first() {
        // Two that differ are no length at all.
        Some(first) if lengths.iter().all(|one| one == first) => {
            first.parse().ok().map(Body::Length)
        }
        Some(_) => None,
        None if else_to_end => Some(Body::ToEnd),
        None => Some(Body::None),
    }
}

fn copy_exactly(from: &mut impl Read, to: &mut impl Write, mut left: u64) -> io::Result<()> {
    let mut buffer = [0u8; 16 * 1024];
    while left > 0 {
        let most = buffer
            .len()
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        let read = from.read(&mut buffer[..most])?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        to.write_all(&buffer[..read])?;
        to.flush()?;
        left -= read as u64;
    }
    Ok(())
}

/// Passes a body on; one with no length of its own goes in chunks, so where it breaks off is seen at the other end.
fn pass_body(from: &mut impl BufRead, to: &mut impl Write, body: Body) -> io::Result<()> {
    let malformed = || io::Error::from(io::ErrorKind::InvalidData);
    match body {
        Body::None => Ok(()),
        Body::Length(length) => copy_exactly(from, to, length),
        Body::Chunked => loop {
            let mut line = Vec::new();
            from.by_ref().take(1024).read_until(b'\n', &mut line)?;
            let said = String::from_utf8_lossy(&line);
            let size = said.split(';').next().unwrap_or_default().trim();
            let size = u64::from_str_radix(size, 16).map_err(|_| malformed())?;
            if size == 0 {
                // What may follow the last chunk is of the hop.
                loop {
                    let mut trailer = Vec::new();
                    let read = from.by_ref().take(8192).read_until(b'\n', &mut trailer)?;
                    if read == 0 {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    if trailer == b"\r\n" || trailer == b"\n" {
                        break;
                    }
                }
                to.write_all(b"0\r\n\r\n")?;
                return to.flush();
            }
            to.write_all(format!("{size:x}\r\n").as_bytes())?;
            copy_exactly(from, to, size)?;
            let mut end = [0u8; 2];
            from.read_exact(&mut end)?;
            if end != *b"\r\n" {
                return Err(malformed());
            }
            to.write_all(b"\r\n")?;
            to.flush()?;
        },
        Body::ToEnd => loop {
            let read = {
                let some = from.fill_buf()?;
                if !some.is_empty() {
                    to.write_all(format!("{:x}\r\n", some.len()).as_bytes())?;
                    to.write_all(some)?;
                    to.write_all(b"\r\n")?;
                }
                some.len()
            };
            if read == 0 {
                to.write_all(b"0\r\n\r\n")?;
                return to.flush();
            }
            to.flush()?;
            from.consume(read);
        },
    }
}

/// Answers a page that couldn't be reached with why.
fn refuse(page: &mut impl Write, line: &str) -> io::Result<()> {
    answer(
        page,
        502,
        "text/html; charset=utf-8",
        None,
        reason_page(line).as_bytes(),
    )
}

fn answer(
    page: &mut impl Write,
    status: u16,
    content_type: &str,
    location: Option<&str>,
    body: &[u8],
) -> io::Result<()> {
    let mut headers: Headers = vec![
        ("content-type".into(), content_type.into()),
        ("cache-control".into(), "no-store".into()),
        ("content-length".into(), body.len().to_string()),
        ("connection".into(), "close".into()),
    ];
    if let Some(location) = location {
        headers.push(("location".into(), location.into()));
    }
    page.write_all(&head_of(&format!("HTTP/1.1 {status} "), &headers))?;
    page.write_all(body)?;
    page.flush()
}

/// Why a request couldn't be passed on.
enum Failed {
    Open(OpenFailed),
    /// The app took the connection and never sent its headers.
    Stalled,
    /// It broke before any headers, over a socket used already or not.
    Broke {
        used: bool,
    },
    /// The page went, or its answer had begun: there is nobody to say it to.
    Over,
}

/// Calls something off after a while, unless it is dropped first.
struct Deadline {
    _wait: Sender<()>,
    over: Arc<AtomicBool>,
}

impl Deadline {
    fn new(within: Duration, call_off: Close) -> Deadline {
        let (wait, waiting) = mpsc::channel();
        let over = Arc::new(AtomicBool::new(false));
        let said = over.clone();
        thread::spawn(move || {
            if waiting.recv_timeout(within) == Err(mpsc::RecvTimeoutError::Timeout) {
                said.store(true, Ordering::SeqCst);
                call_off();
            }
        });
        Deadline { _wait: wait, over }
    }
}

/// A secret of 24 random bytes, in hex.
fn random() -> io::Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|_| io::Error::other("no randomness for a secret"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A request's cookies, each with its name.
fn cookies(headers: &Headers) -> Vec<(&str, &str)> {
    (headers.iter())
        .filter(|(name, _)| name == "cookie")
        .flat_map(|(_, value)| value.split(';'))
        .filter_map(|one| one.trim().split_once('='))
        .collect()
}

/// What is closed as the tunnel does, or as this is dropped.
struct Registered {
    held: Arc<Held>,
    id: u64,
}

impl Drop for Registered {
    fn drop(&mut self) {
        let close = locked(&self.held.open).remove(&self.id);
        if let Some(close) = close {
            close();
        }
    }
}

impl Loopback {
    /// Opens an address for the run `worker` reaches.
    pub fn open(worker: Arc<dyn Worker>) -> io::Result<Loopback> {
        Loopback::open_within(worker, ANSWER_WITHIN)
    }

    pub fn open_within(worker: Arc<dyn Worker>, answer_within: Duration) -> io::Result<Loopback> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let host = format!("127.0.0.1:{}", listener.local_addr()?.port());
        let secret = random()?;
        let joins = (
            format!("althar-tunnel-{}", listener.local_addr()?.port()),
            random()?,
        );
        let held = Arc::new(Held {
            worker,
            origin: format!("http://{host}"),
            host: host.clone(),
            secret: secret.clone(),
            joins,
            answer_within,
            gone: AtomicBool::new(false),
            next: AtomicU64::new(0),
            open: Mutex::default(),
            sockets: Mutex::default(),
            freed: Condvar::new(),
        });
        let listening = held.clone();
        thread::Builder::new()
            .name("althar-tunnel".into())
            .spawn(move || {
                for page in listener.incoming() {
                    if listening.gone.load(Ordering::SeqCst) {
                        return;
                    }
                    let Ok(page) = page else { continue };
                    let Some(registered) = listening.page(&page) else {
                        continue;
                    };
                    let held = listening.clone();
                    thread::spawn(move || {
                        let _registered = registered;
                        let _ = held.serve(page);
                    });
                }
            })?;
        Ok(Loopback {
            origin: held.origin.clone(),
            host,
            secret,
            held,
        })
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.held.gone.store(true, Ordering::SeqCst);
        let open: Vec<Close> = locked(&self.held.open)
            .drain()
            .map(|(_, close)| close)
            .collect();
        for close in open {
            close();
        }
        locked(&self.held.sockets).idle.clear();
        self.held.freed.notify_all();
        // The listener waits for a connection: one more ends it.
        let _ = TcpStream::connect(&self.held.host);
    }
}

impl Held {
    fn register(self: &Arc<Self>, close: Close) -> Registered {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        locked(&self.open).insert(id, close.clone());
        // Closed meanwhile: its own list was emptied before this was on it.
        if self.gone.load(Ordering::SeqCst) {
            close();
        }
        Registered {
            held: self.clone(),
            id,
        }
    }

    /// A connection of the page's, unless it has as many as it may.
    fn page(self: &Arc<Self>, page: &TcpStream) -> Option<Registered> {
        if locked(&self.open).len() >= MOST_CONNECTIONS + AT_ONCE {
            return None;
        }
        let closing = page.try_clone().ok()?;
        Some(self.register(Arc::new(move || {
            let _ = closing.shutdown(Shutdown::Both);
        })))
    }

    /// Whether a request is the page's own: its secret, on this host, from this origin where it says one. A WebSocket's,
    /// which can't carry the secret, is known by its cookie, and says its origin.
    fn allows(&self, head: &Head, joins: bool) -> bool {
        let path = head.first.1.as_str();
        let mut origins = (head.headers.iter())
            .filter(|(name, _)| name == "origin")
            .peekable();
        let from = origins.peek().is_some();
        let given = header(&head.headers, PREVIEW_HEADER).unwrap_or_default();
        let known = same(given.as_bytes(), self.secret.as_bytes())
            || (joins && from && self.has_cookie(&head.headers));
        known
            && header(&head.headers, "host") == Some(&*self.host)
            && origins.all(|(_, origin)| *origin == self.origin)
            && path.starts_with('/')
            && !path.starts_with("//")
            && !path.contains('\\')
    }

    fn has_cookie(&self, headers: &Headers) -> bool {
        (cookies(headers).iter()).any(|(name, value)| {
            *name == self.joins.0 && same(value.as_bytes(), self.joins.1.as_bytes())
        })
    }

    /// The cookie, as an answer to a page that hasn't it gives it.
    fn cookie(&self, asked: &Headers) -> Option<(String, String)> {
        (!self.has_cookie(asked)).then(|| {
            let (name, value) = &self.joins;
            let cookie = format!("{name}={value}; HttpOnly; SameSite=Strict; Path=/");
            ("set-cookie".to_owned(), cookie)
        })
    }

    /// The headers a request goes to the app with, as from its own origin.
    fn outgoing(&self, headers: &Headers) -> Headers {
        let mut out = headers_for(headers, &["host", "origin", "referer", "cookie"]);
        // The page's own cookies, and not the tunnel's.
        let kept: Vec<String> = (cookies(headers).iter())
            .filter(|(name, _)| *name != self.joins.0)
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        if !kept.is_empty() {
            out.push(("cookie".into(), kept.join("; ")));
        }
        out.push(("host".into(), "localhost".into()));
        if header(headers, "origin").is_some() {
            out.push(("origin".into(), REMOTE.into()));
        }
        out
    }

    fn serve(self: &Arc<Self>, mut page: TcpStream) -> io::Result<()> {
        page.set_nodelay(true)?;
        page.set_read_timeout(Some(HEAD_WITHIN))?;
        let mut from = BufReader::new(page.try_clone()?);
        let Some(head) = read_head(&mut from, true)? else {
            return page.write_all(b"HTTP/1.1 400 \r\nconnection: close\r\n\r\n");
        };
        let forbidden = |page: &mut TcpStream| {
            // Kept by no one: gone back to as Althar sends it, it is asked again.
            page.write_all(b"HTTP/1.1 403 \r\ncache-control: no-store\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
        };
        let method = head.first.0.clone();
        let upgrade = listed(&head.headers, "connection").contains(&"upgrade".to_owned());
        if !self.allows(&head, upgrade) || !METHODS.contains(&method.as_str()) {
            return forbidden(&mut page);
        }
        if upgrade && header(&head.headers, "upgrade").is_some() {
            let web = listed(&head.headers, "upgrade") == ["websocket"]
                && header(&head.headers, "sec-websocket-key").is_some();
            return if method == "GET" && web {
                page.set_read_timeout(None)?;
                self.upgrade(page, from, &head)
            } else {
                Ok(())
            };
        }
        let Some(body) = body_of(&head.headers, false) else {
            return page.write_all(b"HTTP/1.1 400 \r\nconnection: close\r\n\r\n");
        };
        page.set_read_timeout(Some(BODY_WITHIN))?;
        let read = matches!(method.as_str(), "GET" | "HEAD")
            && matches!(body, Body::None | Body::Length(0));
        let mut failed = self.pass(&mut page, &mut from, &head, body);
        // A worker can still be letting go of the last page's sockets, and a dev server can close an idle one while the
        // next request is on its way: a read with no body is tried once more, before any headers.
        let again = match &failed {
            Err(Failed::Broke { used }) => *used,
            Err(Failed::Open(open)) => open.unreached,
            _ => false,
        };
        if read && again {
            failed = self.pass(&mut page, &mut from, &head, body);
        }
        let preview = words().main.app.preview;
        match failed {
            Ok(()) | Err(Failed::Over) => Ok(()),
            Err(Failed::Stalled) => refuse(&mut page, preview.stalled),
            Err(Failed::Broke { .. }) => refuse(&mut page, preview.unavailable),
            Err(Failed::Open(open)) => {
                let said = open.line.as_deref().unwrap_or(preview.unavailable);
                let whole = (read && !open.answered)
                    .then(|| self.worker.whole(&head.first.1, &method))
                    .flatten();
                match whole {
                    None => refuse(&mut page, said),
                    Some(Err(open)) => refuse(
                        &mut page,
                        open.line.as_deref().unwrap_or(preview.unavailable),
                    ),
                    Some(Ok(whole)) => self.whole(&mut page, &whole, method == "HEAD"),
                }
            }
        }
    }

    /// Answers with a page read whole.
    fn whole(&self, page: &mut TcpStream, whole: &Whole, head: bool) -> io::Result<()> {
        let location = (whole.location.as_deref()).and_then(|to| link_for(to, &self.origin));
        if let Some(away) = leaving(whole.status, whole.location.as_deref(), location.as_deref()) {
            return refuse(page, &away);
        }
        let body: &[u8] = if head { &[] } else { &whole.body };
        answer(
            page,
            whole.status,
            &whole.content_type,
            location.as_deref(),
            body,
        )
    }

    /// Takes a socket for a request: one kept, or a new one, once fewer than may be are busy.
    fn take(self: &Arc<Self>) -> Result<(Kept, Taken), Failed> {
        let mut sockets = locked(&self.sockets);
        while sockets.busy >= AT_ONCE {
            if self.gone.load(Ordering::SeqCst) {
                return Err(Failed::Over);
            }
            sockets = self
                .freed
                .wait(sockets)
                .unwrap_or_else(|poison| poison.into_inner());
        }
        sockets.busy += 1;
        let taken = Taken(self.clone());
        if let Some(kept) = sockets.idle.pop() {
            return Ok((kept, taken));
        }
        drop(sockets);
        let socket = self.worker.open().map_err(Failed::Open)?;
        Ok((
            Kept {
                id: self.next.fetch_add(1, Ordering::Relaxed),
                read: BufReader::new(socket.read),
                write: socket.write,
                close: socket.close,
                used: false,
            },
            taken,
        ))
    }

    /// Keeps a socket for the next request, for a moment.
    fn keep(self: &Arc<Self>, mut kept: Kept) {
        kept.used = true;
        let id = kept.id;
        {
            let mut sockets = locked(&self.sockets);
            if self.gone.load(Ordering::SeqCst) {
                return;
            }
            sockets.idle.push(kept);
        }
        let held = Arc::downgrade(self);
        thread::spawn(move || {
            thread::sleep(KEPT_FOR);
            if let Some(held) = held.upgrade() {
                let mut sockets = locked(&held.sockets);
                let old = (sockets.idle.iter()).position(|one| one.id == id);
                let old = old.map(|at| sockets.idle.remove(at));
                drop(sockets);
                drop(old);
            }
        });
    }

    /// Passes a request on to the app, and its answer back.
    fn pass(
        self: &Arc<Self>,
        page: &mut TcpStream,
        from: &mut BufReader<TcpStream>,
        head: &Head,
        body: Body,
    ) -> Result<(), Failed> {
        let (mut socket, taken) = self.take()?;
        let used = socket.used;
        let registered = self.register(socket.close.clone());
        let broke = |_: io::Error| Failed::Broke { used };
        let mut headers = self.outgoing(&head.headers);
        if body == Body::Chunked {
            headers.push(("transfer-encoding".into(), "chunked".into()));
        }
        headers.push(("connection".into(), "keep-alive".into()));
        let first = format!("{} {} HTTP/1.1", head.first.0, head.first.1);
        let deadline = Deadline::new(self.answer_within, socket.close.clone());
        // Gone while it waits, as the page moves on: the socket is let go at once.
        let watching = (body == Body::None).then(|| Watching::new(page, socket.close.clone()));
        let sent = (socket.write.write_all(&head_of(&first, &headers)))
            .and_then(|()| pass_body(from, &mut socket.write, body))
            .and_then(|()| socket.write.flush());
        let said = sent.and_then(|()| {
            loop {
                let said = read_head(&mut socket.read, false)?
                    .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
                let status: u16 = said.first.0.parse().unwrap_or(502);
                // An early word (100, 103) comes before the answer.
                if !(100..200).contains(&status) {
                    return Ok((status, said));
                }
            }
        });
        if deadline.over.load(Ordering::SeqCst) {
            return Err(Failed::Stalled);
        }
        drop(deadline);
        if watching.as_ref().is_some_and(|watching| watching.went()) {
            return Err(Failed::Over);
        }
        let (status, said) = said.map_err(broke)?;
        let sent_to = header(&said.headers, "location");
        let location = sent_to.and_then(|to| link_for(to, &self.origin));
        if let Some(away) = leaving(status, sent_to, location.as_deref()) {
            let _ = refuse(page, &away);
            return Ok(());
        }
        let empty = head.first.0 == "HEAD" || matches!(status, 204 | 304);
        let framed = if empty {
            Some(Body::None)
        } else {
            body_of(&said.headers, true)
        };
        let framed = framed.ok_or(Failed::Broke { used: false })?;
        let mut back = headers_for(&said.headers, &["location", "set-cookie"]);
        if let Some(location) = location {
            back.push(("location".into(), location));
        }
        back.extend(
            (said.headers.iter())
                .filter(|(name, _)| name == "set-cookie")
                .map(|(name, cookie)| (name.clone(), cookie_for(cookie))),
        );
        back.extend(self.cookie(&head.headers));
        if matches!(framed, Body::Chunked | Body::ToEnd) {
            back.retain(|(name, _)| name != "content-length");
            back.push(("transfer-encoding".into(), "chunked".into()));
        }
        back.push(("connection".into(), "close".into()));
        let passed = page
            .write_all(&head_of(&format!("HTTP/1.1 {status} "), &back))
            .and_then(|()| pass_body(&mut socket.read, page, framed));
        let keeps = said.keeps
            && framed != Body::ToEnd
            && !listed(&said.headers, "connection").contains(&"close".to_owned());
        if passed.is_ok() && keeps {
            // Kept open: off the list of what closes with this request, on the tunnel's own.
            registered.leave();
            self.keep(socket);
        }
        drop(taken);
        passed.map_err(|_| Failed::Over)
    }

    /// Joins a page's WebSocket to one of the app's, over a socket of its own.
    fn upgrade(
        self: &Arc<Self>,
        mut page: TcpStream,
        from: BufReader<TcpStream>,
        head: &Head,
    ) -> io::Result<()> {
        let Ok(mut worker) = self.worker.open() else {
            return Ok(());
        };
        let _registered = self.register(worker.close.clone());
        let mut headers = self.outgoing(&head.headers);
        headers.push(("connection".into(), "Upgrade".into()));
        headers.push(("upgrade".into(), "websocket".into()));
        let first = format!("GET {} HTTP/1.1", head.first.1);
        worker.write.write_all(&head_of(&first, &headers))?;
        worker.write.write_all(from.buffer())?;
        worker.write.flush()?;
        let mut sending = page.try_clone()?;
        let (mut write, close) = (worker.write, worker.close.clone());
        let up = thread::spawn(move || {
            let _ = pump(&mut sending, &mut write);
            close();
        });
        let _ = pump(&mut worker.read, &mut page);
        (worker.close)();
        let _ = page.shutdown(Shutdown::Both);
        let _ = up.join();
        Ok(())
    }
}

fn pump(from: &mut impl Read, to: &mut impl Write) -> io::Result<()> {
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let read = from.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        to.write_all(&buffer[..read])?;
        to.flush()?;
    }
}

impl Registered {
    /// Leaves it open: whoever keeps it closes it.
    fn leave(self) {
        locked(&self.held.open).remove(&self.id);
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        (self.close)();
    }
}

/// A request's turn at a socket.
struct Taken(Arc<Held>);

impl Drop for Taken {
    fn drop(&mut self) {
        locked(&self.0.sockets).busy -= 1;
        self.0.freed.notify_one();
    }
}

/// Sees the page go while its request waits: it sends nothing more after one without a body.
struct Watching {
    went: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    page: Option<TcpStream>,
}

impl Watching {
    fn new(page: &TcpStream, close: Close) -> Watching {
        let went = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let watched = page.try_clone().ok();
        if let Some(watching) = page.try_clone().ok().filter(|_| watched.is_some()) {
            let (went, done) = (went.clone(), done.clone());
            // A peek waits as long as a read may; between two, whether it is still wanted.
            let _ = watching.set_read_timeout(Some(Duration::from_millis(500)));
            thread::spawn(move || {
                let mut byte = [0u8; 1];
                while !done.load(Ordering::SeqCst) {
                    match watching.peek(&mut byte) {
                        Ok(0) => {}
                        Ok(_) => return,
                        Err(why)
                            if matches!(
                                why.kind(),
                                io::ErrorKind::WouldBlock
                                    | io::ErrorKind::TimedOut
                                    | io::ErrorKind::Interrupted
                            ) =>
                        {
                            continue;
                        }
                        Err(_) => {}
                    }
                    if !done.load(Ordering::SeqCst) {
                        went.store(true, Ordering::SeqCst);
                        close();
                    }
                    return;
                }
            });
        }
        Watching {
            went,
            done,
            page: watched,
        }
    }

    /// Whether it went; watched no more.
    fn went(&self) -> bool {
        self.went.load(Ordering::SeqCst)
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        if let Some(page) = &self.page {
            let _ = page.set_read_timeout(Some(BODY_WITHIN));
        }
    }
}

/// Whether two are the same, in a time that says nothing of where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |all, (a, b)| all | (a ^ b)) == 0
}
