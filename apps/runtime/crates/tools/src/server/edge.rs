//! HTTP, as agents' clients meet it: who may ask, how a request has to be written, and how its answer is, held to the
//! TypeScript's byte for byte (tests/wire.rs), but for what decides who is let in.

use std::sync::Arc;

use althar_rules::json::Json;
use althar_wire::wire::mended;
use bytes::{Bytes, BytesMut};
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::header::{
    ACCEPT, ALLOW, AUTHORIZATION, CACHE_CONTROL, CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, HOST,
    HeaderMap, HeaderName, HeaderValue, ORIGIN,
};
use hyper::{Method, Request, Response, StatusCode, Version};

use super::rpc::{INVALID_REQUEST, Message, PARSE, SERVER, refused};
use super::stream::Answered;
use super::{Host, Shared, calls, mounts};

/// The versions of the protocol spoken, the newest first.
pub(super) const VERSIONS: [&str; 5] = [
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
    "2024-10-07",
];

const VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");
/// The most a request's body may be, and the most messages in one.
const MOST_BYTES: usize = 4 * 1024 * 1024;
const MOST_MESSAGES: usize = 100;
/// The most read of a body that is refused, so its client, still sending, hears why before the connection closes.
const MOST_LET_GO: usize = 2 * MOST_BYTES;

const NOT_JSON: &str = "Parse error: Invalid JSON";

/// How long a client is told its idle connection is kept (`HEAD_WITHIN`, a second over it).
const KEPT: &str = "timeout=600";

pub(super) type Answer = Response<Answered>;

/// A request refused, with what of it was never read.
pub(super) struct Refused {
    pub answer: Box<Answer>,
    pub body: Option<Incoming>,
}

/// Answers a request.
pub(super) async fn respond<H: Host>(
    shared: &Arc<Shared<H>>,
    request: Request<Incoming>,
) -> Answer {
    let kept = is_kept(&request);
    let mut answer = match answered(shared, request).await {
        Ok(answer) => answer,
        Err(Refused { answer, body }) => {
            if let Some(body) = body {
                let_go(body).await;
            }
            *answer
        }
    };
    let headers = answer.headers_mut();
    if kept && !headers.contains_key(CONNECTION) {
        headers.insert(CONNECTION, HeaderValue::from_static("keep-alive"));
        headers.insert("keep-alive", HeaderValue::from_static(KEPT));
    }
    answer
}

async fn answered<H: Host>(
    shared: &Arc<Shared<H>>,
    request: Request<Incoming>,
) -> Result<Answer, Refused> {
    let (head, body) = request.into_parts();
    let headers = &head.headers;
    if (head.uri.path_and_query()).is_some_and(|path| path.as_str() == mounts::PATH) {
        return mounts::pass_on(&shared.mounts, &head, body).await;
    }
    let token = token(headers);
    let refuse = |answer: Answer, body| Refused {
        answer: Box::new(answer),
        body: Some(body),
    };
    let Some(grant) = token.and_then(|token| shared.grants.whose(token)) else {
        return Err(refuse(empty(StatusCode::UNAUTHORIZED), body));
    };
    if let Some(why) = from_elsewhere(headers) {
        return Err(refuse(refusal(StatusCode::FORBIDDEN, SERVER, &why), body));
    }
    let wrong = match head.method {
        Method::POST => wrongly_written(headers),
        Method::GET if !accepts(headers, "text/event-stream") => Some(refusal(
            StatusCode::NOT_ACCEPTABLE,
            SERVER,
            "Not Acceptable: Client must accept text/event-stream",
        )),
        Method::GET | Method::DELETE => unknown_version(headers),
        _ => Some(no_such_method()),
    };
    if let Some(answer) = wrong {
        return Err(refuse(answer, body));
    }
    match head.method {
        Method::GET => return Ok(streamed(Answered::listening())),
        Method::DELETE => return Ok(empty(StatusCode::OK)),
        _ => {}
    }
    let body = whole(headers, body).await?;
    let read = messages(&body).and_then(|messages| {
        let begins = messages.iter().any(calls::begins);
        if begins && messages.len() > 1 {
            let why = "Invalid Request: Only one initialization request is allowed";
            let refused = refusal(StatusCode::BAD_REQUEST, INVALID_REQUEST, why);
            return Err(Box::new(refused));
        }
        match unknown_version(headers) {
            Some(answer) if !begins => Err(Box::new(answer)),
            _ => Ok(messages),
        }
    });
    let messages = read.map_err(|answer| Refused { answer, body: None })?;
    Ok(calls::answer(shared, &grant, messages)
        .map_or_else(|| empty(StatusCode::ACCEPTED), streamed))
}

/// Whether the connection stays for its client's next request.
fn is_kept(request: &Request<Incoming>) -> bool {
    let closes = (request.headers().get_all(CONNECTION).iter())
        .any(|said| said.as_bytes().eq_ignore_ascii_case(b"close"));
    request.version() == Version::HTTP_11 && !closes
}

/// The token of an `Authorization: Bearer …`.
pub(super) fn token(headers: &HeaderMap) -> Option<&str> {
    let said = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let token = said.strip_prefix("Bearer ")?;
    (!token.is_empty() && !token.contains(char::is_whitespace)).then_some(token)
}

/// Whether a name is this computer's own.
fn is_here(host: &str) -> bool {
    (["127.0.0.1", "localhost", "[::1]"].iter()).any(|here| here.eq_ignore_ascii_case(host))
}

/// Why a request isn't one an agent on this computer makes: a page in a browser, which a name of its own can bring here
/// (DNS rebinding), says where it is from. The TypeScript asks only for the token.
pub(super) fn from_elsewhere(headers: &HeaderMap) -> Option<String> {
    let Some(host) = headers.get(HOST) else {
        return Some("Missing Host header".to_owned());
    };
    let host = said(host);
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|digit| digit.is_ascii_digit()) => name,
        _ => &host,
    };
    if !is_here(name) {
        return Some(format!("Invalid Host header: {host}"));
    }
    let origin = said(headers.get(ORIGIN)?);
    let from = url::Url::parse(&origin).ok();
    let here = from.is_some_and(|from| from.host_str().is_some_and(is_here));
    (!here).then(|| format!("Invalid Origin header: {origin}"))
}

/// A header as Node reads it: each byte a character.
fn said(value: &HeaderValue) -> String {
    value.as_bytes().iter().copied().map(char::from).collect()
}

/// A header sent more than once, as Node reads it: one after another.
pub(super) fn all(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    let each: Vec<String> = headers.get_all(name).iter().map(said).collect();
    (!each.is_empty()).then(|| each.join(", "))
}

fn accepts(headers: &HeaderMap, kind: &str) -> bool {
    all(headers, ACCEPT).is_some_and(|accept| accept.contains(kind))
}

/// What a POST has to say of itself, and doesn't.
fn wrongly_written(headers: &HeaderMap) -> Option<Answer> {
    if !accepts(headers, "application/json") || !accepts(headers, "text/event-stream") {
        let why = "Not Acceptable: Client must accept both application/json and text/event-stream";
        return Some(refusal(StatusCode::NOT_ACCEPTABLE, SERVER, why));
    }
    let kind = headers.get(CONTENT_TYPE).map(said).unwrap_or_default();
    let kind = kind.split(';').next().unwrap_or_default().trim();
    (!kind.eq_ignore_ascii_case("application/json")).then(|| {
        let why = "Unsupported Media Type: Content-Type must be application/json";
        refusal(StatusCode::UNSUPPORTED_MEDIA_TYPE, SERVER, why)
    })
}

/// A version of the protocol that isn't spoken here, where the request names one.
fn unknown_version(headers: &HeaderMap) -> Option<Answer> {
    let version = all(headers, VERSION)?;
    (!VERSIONS.contains(&version.as_str())).then(|| {
        let why = format!(
            "Bad Request: Unsupported protocol version: {version} (supported versions: {})",
            VERSIONS.join(", ")
        );
        refusal(StatusCode::BAD_REQUEST, SERVER, &why)
    })
}

/// A body whole, where it isn't too large to be read.
async fn whole(headers: &HeaderMap, mut body: Incoming) -> Result<BytesMut, Refused> {
    let too_large = |body| {
        let why = format!("Payload Too Large: Request body must not exceed {MOST_BYTES} bytes");
        Refused {
            answer: Box::new(refusal(StatusCode::PAYLOAD_TOO_LARGE, SERVER, &why)),
            body: Some(body),
        }
    };
    let length = headers
        .get(CONTENT_LENGTH)
        .and_then(|length| length.to_str().ok());
    let length = length.and_then(|length| length.parse::<u64>().ok());
    if length.is_some_and(|length| length > MOST_BYTES as u64) {
        return Err(too_large(body));
    }
    let mut read = BytesMut::new();
    while let Some(frame) = body.frame().await {
        // Its client left, or wrote it wrong: nobody hears the answer, or it is told the body can't be read.
        let Ok(frame) = frame else {
            return Err(Refused {
                answer: Box::new(refusal(StatusCode::BAD_REQUEST, PARSE, NOT_JSON)),
                body: None,
            });
        };
        if let Some(data) = frame.data_ref() {
            read.extend_from_slice(data);
        }
        if read.len() > MOST_BYTES {
            return Err(too_large(body));
        }
    }
    Ok(read)
}

/// The messages of a body: one, or a list of them.
fn messages(body: &[u8]) -> Result<Vec<Message>, Box<Answer>> {
    let refused = |code, why: &str| Box::new(refusal(StatusCode::BAD_REQUEST, code, why));
    // As a TextDecoder reads it: what isn't UTF-8 made U+FFFD, and no byte order mark.
    let text = String::from_utf8_lossy(body);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let Ok(read) = serde_json::from_slice::<Json>(&mended(text.as_bytes())) else {
        return Err(refused(PARSE, NOT_JSON));
    };
    let each = match &read {
        Json::Array(each) if each.len() > MOST_MESSAGES => {
            let why = format!("Invalid Request: Batch must not exceed {MOST_MESSAGES} messages");
            return Err(refused(INVALID_REQUEST, &why));
        }
        Json::Array(each) => each.as_slice(),
        one => std::slice::from_ref(one),
    };
    (each.iter().map(Message::read).collect::<Option<_>>())
        .ok_or_else(|| refused(PARSE, "Parse error: Invalid JSON-RPC message"))
}

/// Reads on to the end of a body that is refused, or as far as is worth it.
async fn let_go(mut body: Incoming) {
    let mut read = 0;
    while let Some(Ok(frame)) = body.frame().await {
        read += frame.data_ref().map_or(0, Bytes::len);
        if read > MOST_LET_GO {
            return;
        }
    }
}

pub(super) fn empty(status: StatusCode) -> Answer {
    let mut answer = Response::new(Answered::Whole(None));
    *answer.status_mut() = status;
    answer
}

pub(super) fn refusal(status: StatusCode, code: i32, why: &str) -> Answer {
    let mut answer = Response::new(Answered::Whole(Some(Bytes::from(refused(code, why)))));
    *answer.status_mut() = status;
    let json = HeaderValue::from_static("application/json");
    answer.headers_mut().insert(CONTENT_TYPE, json);
    answer
}

fn no_such_method() -> Answer {
    let mut answer = refusal(
        StatusCode::METHOD_NOT_ALLOWED,
        SERVER,
        "Method not allowed.",
    );
    let allowed = HeaderValue::from_static("GET, POST, DELETE");
    answer.headers_mut().insert(ALLOW, allowed);
    answer
}

/// An answer of server-sent events, which nothing on the way is to keep back or change.
fn streamed(events: Answered) -> Answer {
    let mut answer = Response::new(events);
    let headers = answer.headers_mut();
    for (name, value) in [
        (CONTENT_TYPE, "text/event-stream"),
        (CACHE_CONTROL, "no-cache, no-transform"),
        (CONNECTION, "keep-alive"),
        (HeaderName::from_static("x-accel-buffering"), "no"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    answer
}
