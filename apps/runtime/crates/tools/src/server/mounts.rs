//! The person's MCP servers as an agent on a worker reaches them (`workerMcpMounts`,
//! packages/runtime/src/agents/tools/workerMcp.ts): through this server, by a token of the session's own. What signs the
//! person in to the server stays on this computer, and only what MCP needs of a request or an answer is passed on.

use std::sync::Arc;
use std::time::Duration;

use althar_web::Web;
use bytes::{Bytes, BytesMut};
use futures_util::{StreamExt, stream};
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::header::{
    ACCEPT, ACCEPT_ENCODING, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, HeaderMap, HeaderName,
    HeaderValue, TRANSFER_ENCODING,
};
use hyper::http::request::Parts;
use hyper::{Method, Response, StatusCode};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::{Instant, sleep_until, timeout_at};
use tokio_util::sync::{CancellationToken, DropGuard};
use url::Url;

use super::edge::{Answer, Refused, empty, from_elsewhere, refusal, token};
use super::grants::Grants;
use super::rpc::SERVER;
use super::stream::{Answered, Cut};

/// Where they are reached.
pub(super) const PATH: &str = "/mounted-mcp";

/// The most a request's body may be, how many requests of one mount are under way at once, and how long each may take.
const MOST_BYTES: usize = 1024 * 1024;
const MOST_ACTIVE: usize = 4;
const WITHIN: Duration = Duration::from_secs(10 * 60);

const MCP_VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");
const MCP_SESSION: HeaderName = HeaderName::from_static("mcp-session-id");
const LAST_EVENT: HeaderName = HeaderName::from_static("last-event-id");

/// What a request passes on, and what an answer does.
const ASKED: [HeaderName; 5] = [ACCEPT, CONTENT_TYPE, MCP_VERSION, MCP_SESSION, LAST_EVENT];
const TOLD: [HeaderName; 4] = [CONTENT_TYPE, MCP_VERSION, MCP_SESSION, CACHE_CONTROL];

/// A server an agent on a worker is let in to.
pub(super) struct Mount {
    web: Web,
    upstream: Url,
    headers: HeaderMap,
    active: Arc<Semaphore>,
    /// Cancelled once its token opens nothing more: what is under way ends with it.
    revoked: CancellationToken,
    _revokes: DropGuard,
}

impl Mount {
    pub(super) fn to(
        web: &Web,
        address: &str,
        headers: impl IntoIterator<Item = (String, String)>,
    ) -> Option<Self> {
        let upstream = Url::parse(address).ok()?;
        let is_web = matches!(upstream.scheme(), "http" | "https");
        let signs_in = !upstream.username().is_empty() || upstream.password().is_some();
        if !is_web || signs_in {
            return None;
        }
        let mut kept = HeaderMap::new();
        for (name, value) in headers {
            let name = HeaderName::from_bytes(name.as_bytes()).ok()?;
            kept.append(name, value_of(&value)?);
        }
        // How the body goes is said by what sends it; an answer is asked for as it is, as nothing here unpacks one.
        for name in [CONTENT_LENGTH, TRANSFER_ENCODING, ACCEPT_ENCODING] {
            kept.remove(name);
        }
        let revoked = CancellationToken::new();
        Some(Self {
            web: web.clone(),
            upstream,
            headers: kept,
            active: Arc::new(Semaphore::new(MOST_ACTIVE)),
            _revokes: revoked.clone().drop_guard(),
            revoked,
        })
    }
}

/// A header's value as `Headers` takes one: each character a byte, without the space around it. Nothing prints it.
fn value_of(text: &str) -> Option<HeaderValue> {
    let text = text.trim_matches([' ', '\t', '\r', '\n']);
    let bytes: Option<Vec<u8>> = text.chars().map(|one| u8::try_from(one).ok()).collect();
    let mut value = HeaderValue::from_bytes(&bytes?).ok()?;
    value.set_sensitive(true);
    Some(value)
}

/// One header of several of a name, as `fetch` and Node read them: one after another, but for what a body is, which is
/// the first.
fn one_of(headers: &HeaderMap, name: &HeaderName) -> Option<HeaderValue> {
    let mut each = headers.get_all(name).iter().map(HeaderValue::as_bytes);
    if *name == CONTENT_TYPE {
        return headers.get(name).cloned();
    }
    let mut said = each.next()?.to_vec();
    for more in each {
        said.extend_from_slice(b", ");
        said.extend_from_slice(more);
    }
    HeaderValue::from_bytes(&said).ok()
}

/// One request being passed on: it counts as one of its mount's until its answer has gone whole.
struct Passing {
    _active: OwnedSemaphorePermit,
    revoked: CancellationToken,
    until: Instant,
}

/// Passes a request on to the server its token is for, and its answer back.
pub(super) async fn pass_on(
    mounts: &Grants<Mount>,
    head: &Parts,
    body: Incoming,
) -> Result<Answer, Refused> {
    let refuse = |answer: Answer, body| Refused {
        answer: Box::new(answer),
        body: Some(body),
    };
    let Some(mount) = token(&head.headers).and_then(|token| mounts.whose(token)) else {
        return Err(refuse(empty(StatusCode::UNAUTHORIZED), body));
    };
    if let Some(why) = from_elsewhere(&head.headers) {
        return Err(refuse(refusal(StatusCode::FORBIDDEN, SERVER, &why), body));
    }
    if !matches!(head.method, Method::GET | Method::POST | Method::DELETE) {
        return Err(refuse(empty(StatusCode::METHOD_NOT_ALLOWED), body));
    }
    let Ok(active) = mount.active.clone().try_acquire_owned() else {
        return Err(refuse(empty(StatusCode::TOO_MANY_REQUESTS), body));
    };
    let passing = Passing {
        _active: active,
        revoked: mount.revoked.clone(),
        until: Instant::now() + WITHIN,
    };
    let mut asked = reqwest::Request::new(head.method.clone(), mount.upstream.clone());
    *asked.headers_mut() = mount.headers.clone();
    let web = mount.web.clone();
    // Held no longer, so its token's end is heard while this is under way.
    drop(mount);
    for name in &ASKED {
        if let Some(value) = one_of(&head.headers, name)
            && !asked.headers().contains_key(name)
        {
            asked.headers_mut().insert(name, value);
        }
    }
    let answered = async {
        if head.method == Method::POST {
            *asked.body_mut() = Some(whole(body).await?.into());
        }
        let answer = web.send(asked).await;
        answer.map_err(|_| nothing_said())
    };
    let answered = tokio::select! {
        biased;
        () = passing.revoked.cancelled() => return Err(nothing_said()),
        answered = timeout_at(passing.until, answered) => answered.map_err(|_| nothing_said())??,
    };
    // One sent elsewhere isn't followed: what signs the person in is for the address they gave alone.
    if matches!(answered.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
        return Err(nothing_said());
    }
    Ok(passed_back(answered, passing))
}

fn passed_back(answered: reqwest::Response, passing: Passing) -> Answer {
    let (status, headers) = (answered.status(), answered.headers().clone());
    let state = (answered, passing);
    let body = stream::unfold(Some(state), |state| async {
        let (mut answered, passing) = state?;
        let next = tokio::select! {
            biased;
            () = passing.revoked.cancelled() => Err(Cut),
            () = sleep_until(passing.until) => Err(Cut),
            chunk = answered.chunk() => chunk.map_err(|_| Cut),
        };
        match next {
            Ok(chunk) => chunk.map(|chunk| (Ok(chunk), Some((answered, passing)))),
            Err(cut) => Some((Err(cut), None)),
        }
    });
    let mut answer = Response::new(Answered::Passed(body.boxed()));
    *answer.status_mut() = status;
    for name in TOLD {
        if let Some(value) = one_of(&headers, &name) {
            answer.headers_mut().insert(name, value);
        }
    }
    answer
}

/// Its server gave no answer that can be passed back.
fn nothing_said() -> Refused {
    Refused {
        answer: Box::new(empty(StatusCode::BAD_GATEWAY)),
        body: None,
    }
}

async fn whole(mut body: Incoming) -> Result<Bytes, Refused> {
    let mut read = BytesMut::new();
    while let Some(frame) = body.frame().await {
        // Its client left: nobody hears the answer.
        let frame = frame.map_err(|_| nothing_said())?;
        if let Some(data) = frame.data_ref() {
            read.extend_from_slice(data);
        }
        if read.len() > MOST_BYTES {
            return Err(Refused {
                answer: Box::new(empty(StatusCode::PAYLOAD_TOO_LARGE)),
                body: Some(body),
            });
        }
    }
    Ok(read.freeze())
}
