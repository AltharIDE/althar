//! The runtime's calls to code hosts and trackers, made for it by the app's own client, as Electron's `net.fetch` made
//! them: by the system's proxies, a script's among them, signed in to where one asks, which Node knows nothing of. They
//! come over the control channel (apps/desktop/src/runtime/parent/pipeFetch.ts says what each end says), so there is no
//! port to find and no secret to keep.
//!
//! Each call has a thread for as long as it lasts, which reads no further ahead than the runtime has taken. What a call
//! says holds the person's sign-ins: none of it is logged, nor handed to the app.

use std::collections::HashMap;
use std::io::{self, Read as _};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};
use ureq::http::{self, HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use url::Url;

use super::control::Hidden;
use crate::net::{self, Agents};

/// Pieces of an answer that may be on their way before the runtime says one is taken; it has the same.
const AHEAD: usize = 8;
const PIECE: usize = 128 * 1024;
/// As a browser's.
const REDIRECTS: usize = 20;

/// What the runtime says of a call.
#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub(super) enum Asks {
    Fetch {
        request_id: String,
        url: Hidden,
        method: String,
        headers: Vec<(String, Hidden)>,
        redirect: Redirect,
        /// Its body follows, in pieces.
        body: bool,
    },
    FetchBody {
        request_id: String,
        piece: Hidden,
    },
    FetchSent {
        request_id: String,
    },
    FetchMore {
        request_id: String,
    },
    FetchCancel {
        request_id: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Redirect {
    Follow,
    Manual,
    Error,
}

struct Request {
    url: Url,
    method: Method,
    headers: HeaderMap,
    redirect: Redirect,
}

/// Why a call failed, with the code Node's own `fetch` would have in its cause.
#[derive(Debug, PartialEq, Eq)]
struct Failed {
    message: String,
    code: Option<&'static str>,
}

impl Failed {
    fn said(message: impl Into<String>) -> Failed {
        Failed {
            message: message.into(),
            code: None,
        }
    }
}

impl From<io::Error> for Failed {
    fn from(error: io::Error) -> Failed {
        use io::ErrorKind as Kind;
        let code = match error.kind() {
            Kind::ConnectionRefused => Some("ECONNREFUSED"),
            Kind::ConnectionReset => Some("ECONNRESET"),
            Kind::ConnectionAborted => Some("ECONNABORTED"),
            Kind::BrokenPipe => Some("EPIPE"),
            Kind::HostUnreachable => Some("EHOSTUNREACH"),
            Kind::NetworkUnreachable => Some("ENETUNREACH"),
            Kind::TimedOut | Kind::WouldBlock => Some("ETIMEDOUT"),
            Kind::UnexpectedEof => Some("UND_ERR_SOCKET"),
            _ if unknown(&error) => Some("ENOTFOUND"),
            _ => None,
        };
        Failed {
            message: error.to_string(),
            code,
        }
    }
}

/// Whether a name led nowhere, which Rust has no kind for: Windows says it by its number, the others in std's words.
fn unknown(error: &io::Error) -> bool {
    const WINDOWS: [i32; 2] = [11001, 11004];
    match error.raw_os_error() {
        Some(number) => cfg!(windows) && WINDOWS.contains(&number),
        None => error.to_string().starts_with("failed to lookup address"),
    }
}

impl From<ureq::Error> for Failed {
    fn from(error: ureq::Error) -> Failed {
        let code = match error {
            ureq::Error::Io(error) => return error.into(),
            ureq::Error::HostNotFound => Some("ENOTFOUND"),
            ureq::Error::Timeout(_) => Some("ETIMEDOUT"),
            ureq::Error::ConnectionFailed => Some("ECONNREFUSED"),
            ureq::Error::ConnectProxyFailed(_) => Some("ERR_PROXY_TUNNEL"),
            _ => None,
        };
        Failed {
            message: error.to_string(),
            code,
        }
    }
}

/// How far a call has come, between the pipe's reader and the call's thread.
#[derive(Default)]
struct State {
    /// The request and its body, until it is whole and made.
    request: Option<(Request, Vec<u8>)>,
    /// How many pieces may go before the runtime takes one.
    room: usize,
    cancelled: bool,
}

#[derive(Default)]
struct Call {
    state: Mutex<State>,
    changed: Condvar,
}

impl Call {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn cancel(&self) {
        self.state().cancelled = true;
        self.changed.notify_all();
    }

    /// Waits until a piece may go: false where the call is off.
    fn may_send(&self) -> bool {
        let mut state = self.state();
        while state.room == 0 && !state.cancelled {
            state = (self.changed.wait(state)).unwrap_or_else(PoisonError::into_inner);
        }
        if state.cancelled {
            return false;
        }
        state.room -= 1;
        true
    }
}

/// Says something to the runtime: false where it is gone.
type Says = Arc<dyn Fn(&Value) -> bool + Send + Sync>;

/// One launch's calls.
pub(super) struct Fetching {
    calls: Arc<Mutex<HashMap<String, Arc<Call>>>>,
    says: Says,
}

impl Fetching {
    pub fn new(says: impl Fn(&Value) -> bool + Send + Sync + 'static) -> Fetching {
        Fetching {
            calls: Arc::default(),
            says: Arc::new(says),
        }
    }

    /// Whether a message of this type is of a call.
    pub fn is_of(kind: &str) -> bool {
        kind == "fetch" || kind.starts_with("fetch-")
    }

    fn call(&self, request_id: &str) -> Option<Arc<Call>> {
        let calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        calls.get(request_id).cloned()
    }

    pub fn hear(&self, asks: Asks) {
        match asks {
            Asks::Fetch {
                request_id,
                url,
                method,
                headers,
                redirect,
                body,
            } => {
                let request = match request(&url.0, &method, headers, redirect) {
                    Ok(request) => request,
                    Err(failed) => return say_failed(&self.says, &request_id, &failed),
                };
                let call = Arc::new(Call {
                    state: Mutex::new(State {
                        request: Some((request, Vec::new())),
                        room: AHEAD,
                        cancelled: false,
                    }),
                    changed: Condvar::new(),
                });
                (self.calls.lock().unwrap_or_else(PoisonError::into_inner))
                    .insert(request_id.clone(), call);
                if !body {
                    self.make(request_id);
                }
            }
            Asks::FetchBody { request_id, piece } => {
                let Some(call) = self.call(&request_id) else {
                    return;
                };
                if let (Some((_, body)), Ok(piece)) =
                    (&mut call.state().request, STANDARD.decode(piece.0))
                {
                    body.extend(piece);
                }
                (self.says)(&json!({ "type": "fetch-more", "requestId": request_id }));
            }
            Asks::FetchSent { request_id } => self.make(request_id),
            Asks::FetchMore { request_id } => {
                if let Some(call) = self.call(&request_id) {
                    call.state().room += 1;
                    call.changed.notify_all();
                }
            }
            Asks::FetchCancel { request_id } => {
                let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(call) = calls.remove(&request_id) {
                    call.cancel();
                }
            }
        }
    }

    /// Makes a call whose request is whole, on a thread of its own.
    fn make(&self, request_id: String) {
        let Some(call) = self.call(&request_id) else {
            return;
        };
        let Some((request, body)) = call.state().request.take() else {
            return;
        };
        let (says, calls) = (self.says.clone(), self.calls.clone());
        let id = request_id.clone();
        let made = std::thread::Builder::new()
            .name("althar-runtime-fetch".into())
            .spawn(move || {
                let made = make(&id, &call, request, body, &says);
                (calls.lock().unwrap_or_else(PoisonError::into_inner)).remove(&id);
                match made {
                    Ok(true) => {
                        says(&json!({ "type": "fetch-end", "requestId": id }));
                    }
                    // Called off: nobody waits to hear.
                    Ok(false) => {}
                    Err(failed) if call.state().cancelled => drop(failed),
                    Err(failed) => say_failed(&says, &id, &failed),
                }
            });
        if let Err(error) = made {
            (self.calls.lock().unwrap_or_else(PoisonError::into_inner)).remove(&request_id);
            say_failed(&self.says, &request_id, &error.into());
        }
    }

    /// The runtime is gone, and every call with it.
    pub fn end(&self) {
        let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        for (_, call) in calls.drain() {
            call.cancel();
        }
    }
}

fn say_failed(says: &Says, request_id: &str, failed: &Failed) {
    says(&json!({
        "type": "fetch-failed",
        "requestId": request_id,
        "message": failed.message,
        "code": failed.code,
    }));
}

fn request(
    url: &str,
    method: &str,
    said: Vec<(String, Hidden)>,
    redirect: Redirect,
) -> Result<Request, Failed> {
    let bad = |_: http::Error| Failed::said("the request can't be read");
    let url = Url::parse(url).map_err(|_| Failed::said("the address can't be read"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Failed::said("unknown scheme"));
    }
    let mut headers = HeaderMap::new();
    for (name, value) in said {
        // A header's characters are bytes, each its own (`ByteString`).
        let value: Vec<u8> = (value.0.chars())
            .map(|one| u8::try_from(u32::from(one)).unwrap_or(b'?'))
            .collect();
        headers.append(
            HeaderName::from_bytes(name.as_bytes()).map_err(|error| bad(error.into()))?,
            HeaderValue::from_bytes(&value).map_err(|error| bad(error.into()))?,
        );
    }
    Ok(Request {
        url,
        method: Method::from_bytes(method.as_bytes()).map_err(|error| bad(error.into()))?,
        headers,
        redirect,
    })
}

/// Makes a call and says its answer as it comes: false where it was called off.
fn make(
    request_id: &str,
    call: &Arc<Call>,
    mut request: Request,
    mut body: Vec<u8>,
    says: &Says,
) -> Result<bool, Failed> {
    let mut answer = None;
    for hop in 0..=REDIRECTS {
        if call.state().cancelled {
            return Ok(false);
        }
        let Some(answered) = ask(&request, &body, call)? else {
            return Ok(false);
        };
        let leads = leads(&request, &answered);
        match (request.redirect, leads) {
            (Redirect::Error, Some(_)) => return Err(Failed::said("unexpected redirect")),
            (Redirect::Follow, Some(_)) if hop == REDIRECTS => {
                return Err(Failed::said("redirect count exceeded"));
            }
            (Redirect::Follow, Some(to)) => follow(&mut request, &mut body, answered.status(), to?),
            _ => {
                answer = Some(answered);
                break;
            }
        }
    }
    let Some(answer) = answer else {
        return Err(Failed::said("redirect count exceeded"));
    };
    // A server or a proxy may say any three digits: the runtime's `Response` takes these alone.
    if !(200..=599).contains(&answer.status().as_u16()) {
        return Err(Failed::said(format!(
            "the answer's status is {}",
            answer.status().as_u16()
        )));
    }
    let headers: Vec<(&str, String)> = (answer.headers().iter())
        .map(|(name, value)| {
            let value = value.as_bytes().iter().map(|one| char::from(*one));
            (name.as_str(), value.collect())
        })
        .collect();
    let said = says(&json!({
        "type": "fetch-head",
        "requestId": request_id,
        "status": answer.status().as_u16(),
        "statusText": answer.status().canonical_reason().unwrap_or_default(),
        "headers": headers,
        "url": request.url.as_str(),
    }));
    if !said {
        return Ok(false);
    }
    let mut from = answer.into_body().into_reader();
    let mut piece = vec![0; PIECE];
    loop {
        let read = match from.read(&mut piece) {
            Ok(0) => return Ok(true),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        };
        // Called off, what is left goes unread and its connection closes.
        if !call.may_send() {
            return Ok(false);
        }
        let piece = STANDARD.encode(&piece[..read]);
        if !says(&json!({ "type": "fetch-piece", "requestId": request_id, "piece": piece })) {
            return Ok(false);
        }
    }
}

/// Asks once, by the system's way to where it goes now; none where it was called off meanwhile.
fn ask(
    request: &Request,
    body: &[u8],
    call: &Arc<Call>,
) -> Result<Option<http::Response<ureq::Body>>, Failed> {
    static AGENTS: Agents = Agents::new();
    let mut asked = http::Request::builder()
        .method(request.method.clone())
        .uri(request.url.as_str());
    if let Some(headers) = asked.headers_mut() {
        headers.clone_from(&request.headers);
    }
    let bad = |_: http::Error| Failed::said("the request can't be read");
    // A proxy's script run, or proxies tried in turn, this may take a while.
    let agent = AGENTS.for_url(request.url.as_str());
    if call.state().cancelled {
        return Ok(None);
    }
    // One with no body says nothing of one, but for those a server expects the length of.
    let sized = [Method::POST, Method::PUT, Method::PATCH].contains(&request.method);
    let wanted = {
        let call = call.clone();
        move || !call.state().cancelled
    };
    let answered = net::while_wanted(wanted, || {
        Ok::<_, Failed>(if body.is_empty() && !sized {
            agent.run(asked.body(()).map_err(bad)?)?
        } else {
            agent.run(asked.body(body).map_err(bad)?)?
        })
    });
    match answered {
        Err(_) if call.state().cancelled => Ok(None),
        answered => answered.map(Some),
    }
}

/// Where a redirect leads; none for an answer that isn't one.
fn leads(request: &Request, answer: &http::Response<ureq::Body>) -> Option<Result<Url, Failed>> {
    if !matches!(answer.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    let to = answer.headers().get(header::LOCATION)?;
    let to = String::from_utf8_lossy(to.as_bytes());
    Some(
        (request.url.join(&to).ok())
            .filter(|to| matches!(to.scheme(), "http" | "https"))
            .ok_or_else(|| Failed::said("the redirect leads nowhere")),
    )
}

/// Goes on as `fetch` does: a POST becomes a GET but where it is told to stay one, and what signs it in goes only to where
/// it was meant for.
fn follow(request: &mut Request, body: &mut Vec<u8>, status: StatusCode, to: Url) {
    let gets = match status.as_u16() {
        303 => request.method != Method::GET && request.method != Method::HEAD,
        301 | 302 => request.method == Method::POST,
        _ => false,
    };
    if gets {
        request.method = Method::GET;
        body.clear();
        for of_body in [
            header::CONTENT_TYPE,
            header::CONTENT_ENCODING,
            header::CONTENT_LANGUAGE,
            header::CONTENT_LOCATION,
        ] {
            request.headers.remove(of_body);
        }
    }
    if to.origin() != request.url.origin() {
        for signs in [
            header::AUTHORIZATION,
            header::PROXY_AUTHORIZATION,
            header::COOKIE,
            header::HOST,
        ] {
            request.headers.remove(signs);
        }
    }
    request.url = to;
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::net::{TcpListener, TcpStream, ToSocketAddrs as _};
    use std::sync::mpsc::{self, Receiver};
    use std::thread;
    use std::time::Duration;

    use super::*;

    /// A server that answers each request, its head and its body, on a connection of its own.
    fn server(answers: impl Fn(&str, &[u8], &mut TcpStream) + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).unwrap_or(0) == 0 {
                        break;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8(head).unwrap();
                let long = (head.to_ascii_lowercase().lines())
                    .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok())
                    .unwrap_or(0);
                let mut body = vec![0; long];
                stream.read_exact(&mut body).unwrap();
                answers(&head, &body, &mut stream);
            }
        });
        format!("http://{at}")
    }

    fn says(stream: &mut TcpStream, first: &str, body: &str) {
        let long = body.len();
        write!(
            stream,
            "HTTP/1.1 {first}\r\nConnection: close\r\nContent-Length: {long}\r\n\r\n{body}"
        )
        .unwrap();
    }

    /// The calls of a launch, with what it is told.
    fn calls() -> (Fetching, Receiver<Value>) {
        let (tell, told) = mpsc::channel();
        let fetching = Fetching::new(move |said| tell.send(said.clone()).is_ok());
        (fetching, told)
    }

    fn hear(fetching: &Fetching, said: Value) {
        assert!(Fetching::is_of(said["type"].as_str().unwrap()));
        fetching.hear(serde_json::from_value(said).unwrap());
    }

    fn asks(url: &str, more: Value) -> Value {
        let mut asks = json!({
            "type": "fetch", "requestId": "1", "url": url, "method": "GET", "headers": [], "redirect": "follow", "body": false,
        });
        for (name, value) in more.as_object().unwrap() {
            asks[name] = value.clone();
        }
        asks
    }

    fn next(told: &Receiver<Value>) -> Value {
        told.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    /// An answer whole, each piece taken as it comes: its head and its body.
    fn whole(fetching: &Fetching, told: &Receiver<Value>) -> (Value, Vec<u8>) {
        let head = next(told);
        assert_eq!(head["type"], "fetch-head", "{head}");
        let mut body = Vec::new();
        loop {
            let said = next(told);
            match said["type"].as_str().unwrap() {
                "fetch-piece" => {
                    body.extend(STANDARD.decode(said["piece"].as_str().unwrap()).unwrap());
                    hear(fetching, json!({ "type": "fetch-more", "requestId": "1" }));
                }
                "fetch-end" => return (head, body),
                other => panic!("{other}"),
            }
        }
    }

    #[test]
    fn a_call_is_made_as_it_was_asked_and_answered_as_it_came() {
        let at = server(|head, body, stream| {
            assert!(head.starts_with("POST /graphql?a=b HTTP/1.1\r\n"), "{head}");
            assert!(head.contains("authorization: Bearer token\r\n"), "{head}");
            assert!(head.contains("user-agent: Althar\r\n"), "{head}");
            says(
                stream,
                "404 Not Found\r\nX-One: a\r\nX-One: b",
                &String::from_utf8_lossy(body),
            );
        });
        let (fetching, told) = calls();
        let headers = json!([["authorization", "Bearer token"], ["user-agent", "Althar"]]);
        hear(
            &fetching,
            asks(
                &format!("{at}/graphql?a=b"),
                json!({ "method": "POST", "headers": headers, "body": true }),
            ),
        );
        for piece in ["{\"query\":", "\"é\"}"] {
            hear(
                &fetching,
                json!({ "type": "fetch-body", "requestId": "1", "piece": STANDARD.encode(piece) }),
            );
            assert_eq!(
                next(&told),
                json!({ "type": "fetch-more", "requestId": "1" })
            );
        }
        hear(&fetching, json!({ "type": "fetch-sent", "requestId": "1" }));
        let (head, body) = whole(&fetching, &told);
        assert_eq!(
            (&head["status"], &head["statusText"]),
            (&json!(404), &json!("Not Found"))
        );
        let ones: Vec<&Value> = (head["headers"].as_array().unwrap().iter())
            .filter(|header| header[0] == "x-one")
            .map(|header| &header[1])
            .collect();
        assert_eq!(ones, ["a", "b"]);
        assert_eq!(String::from_utf8(body).unwrap(), "{\"query\":\"é\"}");
    }

    #[test]
    fn a_status_no_response_can_have_is_a_failure() {
        for status in ["999 No", "600 Odd", "101 Switching Protocols"] {
            let at = server(move |_, _, stream| says(stream, status, "body"));
            let (fetching, told) = calls();
            hear(&fetching, asks(&at, json!({})));
            assert_eq!(next(&told)["type"], "fetch-failed", "{status}");
        }
    }

    #[test]
    fn a_large_answer_goes_no_further_ahead_than_the_runtime_takes_it() {
        let large = "large ".repeat(500_000);
        let sent = large.clone();
        let at = server(move |_, _, stream| says(stream, "200 OK", &sent));
        let (fetching, told) = calls();
        hear(&fetching, asks(&at, json!({})));
        assert_eq!(next(&told)["type"], "fetch-head");
        let ahead: Vec<Value> = (0..AHEAD).map(|_| next(&told)).collect();
        assert!(ahead.iter().all(|said| said["type"] == "fetch-piece"));
        // None is taken, so none more comes.
        assert!(told.recv_timeout(Duration::from_millis(300)).is_err());
        let mut body: Vec<u8> = Vec::new();
        let mut keep = |said: &Value| {
            body.extend(STANDARD.decode(said["piece"].as_str().unwrap()).unwrap());
            hear(&fetching, json!({ "type": "fetch-more", "requestId": "1" }));
        };
        ahead.iter().for_each(&mut keep);
        loop {
            let said = next(&told);
            if said["type"] == "fetch-end" {
                break;
            }
            keep(&said);
        }
        assert!(body == large.as_bytes());
    }

    #[test]
    fn a_call_called_off_says_nothing_more_and_lets_its_connection_go() {
        let (gone, went) = mpsc::channel();
        let at = server(move |_, _, stream| {
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: 1000000000\r\n\r\n"
            );
            while stream.write_all(&[b'a'; 64 * 1024]).is_ok() {}
            let _ = gone.send(());
        });
        let (fetching, told) = calls();
        hear(&fetching, asks(&at, json!({})));
        assert_eq!(next(&told)["type"], "fetch-head");
        for _ in 0..AHEAD {
            next(&told);
        }
        hear(
            &fetching,
            json!({ "type": "fetch-cancel", "requestId": "1" }),
        );
        went.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(told.try_recv().is_err());
        assert!(fetching.call("1").is_none());
    }

    #[test]
    fn a_redirect_is_followed_without_what_signs_in_to_the_first_or_left_to_who_asks() {
        let there = server(|head, body, stream| {
            assert!(head.starts_with("GET /log HTTP/1.1\r\n"), "{head}");
            assert!(!head.contains("Bearer"), "{head}");
            assert!(body.is_empty());
            says(stream, "200 OK", "the log");
        });
        let to = format!("{there}/log");
        let leads = to.clone();
        let at = server(move |_, _, stream| {
            says(stream, &format!("302 Found\r\nLocation: {leads}"), "");
        });
        let signed = json!([["authorization", "Bearer token"]]);
        let (fetching, told) = calls();
        hear(
            &fetching,
            asks(&at, json!({ "method": "POST", "headers": signed })),
        );
        let (head, body) = whole(&fetching, &told);
        assert_eq!(
            (&head["url"], body.as_slice()),
            (&json!(to), b"the log".as_slice())
        );
        hear(
            &fetching,
            asks(&at, json!({ "redirect": "manual", "headers": signed })),
        );
        let (head, _) = whole(&fetching, &told);
        assert_eq!(head["status"], 302);
        assert!((head["headers"].as_array().unwrap()).contains(&json!(["location", to])));
        hear(&fetching, asks(&at, json!({ "redirect": "error" })));
        assert_eq!(next(&told)["type"], "fetch-failed");
    }

    #[test]
    fn a_failure_has_the_code_nodes_own_would_have() {
        let shut = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let (fetching, told) = calls();
        hear(&fetching, asks(&format!("http://{shut}/"), json!({})));
        let said = next(&told);
        assert_eq!(
            (&said["type"], &said["code"]),
            (&json!("fetch-failed"), &json!("ECONNREFUSED")),
            "{said}"
        );
        let nowhere = ("nowhere.invalid", 443).to_socket_addrs().unwrap_err();
        assert_eq!(Failed::from(nowhere).code, Some("ENOTFOUND"));
        // Cut off in the middle of its answer.
        let at = server(|_, _, stream| {
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nhalf");
        });
        hear(&fetching, asks(&at, json!({})));
        assert_eq!(next(&told)["type"], "fetch-head");
        let failed = loop {
            let said = next(&told);
            if said["type"] != "fetch-piece" {
                break said;
            }
        };
        assert_eq!(
            (&failed["type"], &failed["code"]),
            (&json!("fetch-failed"), &json!("UND_ERR_SOCKET")),
            "{failed}"
        );
    }

    #[test]
    fn what_a_call_says_is_never_printed_whole() {
        let asks: Asks = serde_json::from_value(asks(
            "https://github.com/?token=secret",
            json!({ "headers": [["authorization", "Bearer secret"]] }),
        ))
        .unwrap();
        assert!(!format!("{asks:?}").contains("secret"));
    }
}
