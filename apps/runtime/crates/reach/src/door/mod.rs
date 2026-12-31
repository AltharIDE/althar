//! A way in to the workspace (`doorway`, packages/runtime/src/api/clients/networkApi.ts): its own network's listener, or the
//! relay. Both run the same authentication, challenge and upgrade to the API; a [`Door`] says who may knock at it, whom its
//! limits count against, and what else is behind it.
//!
//! A device asks for a challenge, signs it, and sends the proof with the request that becomes the API's WebSocket. Nothing
//! refused says why.

mod limits;
mod web_socket;

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SharedClock;
use althar_wire::API_VERSION;
use althar_wire::generated::{ClientIdentity, ClientRole};
use althar_wire::wire;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use futures_util::future::BoxFuture;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming as Body;
use hyper::header::{
    AUTHORIZATION, CACHE_CONTROL, CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, HeaderMap, HeaderName,
    HeaderValue, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_KEY, SEC_WEBSOCKET_PROTOCOL,
    SEC_WEBSOCKET_VERSION, UPGRADE, X_CONTENT_TYPE_OPTIONS,
};
use hyper::http::request::Parts;
use hyper::upgrade::OnUpgrade;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::encoded::is_id;
use crate::identities::{Challenge, ClientIdentities};
use limits::Limits;
pub use web_socket::{SocketIn, SocketOut};

/// The most devices on the API through one door.
const MAX_CONNECTIONS: usize = 32;
/// The longest a request's body may be, and its head.
pub const MAX_BODY: usize = 16 * 1024;
/// How long one request may take, to its answer or to the API.
const WITHIN: Duration = Duration::from_secs(10);
/// The longest a proof may be, as its header carries it.
const MAX_PROOF: usize = 4096;
/// What a device's proof comes after, in its header.
const PROOF: &str = "Althar-Device ";

/// What a request is answered.
pub type Answer = Response<Full<Bytes>>;

/// How a request ended without an answer of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turned {
    /// Refused, saying nothing of why.
    Away,
    /// Its connection is let go of, nothing said: it sent more than a request may hold, or stopped halfway.
    Off,
}

/// Serves the API to a device let in, until its connection closes.
pub trait ServesApi: Send + Sync + 'static {
    fn serve(
        &self,
        identity: ClientIdentity,
        incoming: SocketIn,
        outgoing: SocketOut,
    ) -> BoxFuture<'static, ()>;
}

/// Who knocks: one connection, as its door knows it.
pub struct Visitor {
    /// Whom its requests' limits count against.
    pub client: String,
    /// The name it was let in by, where its door goes by one.
    pub name: Option<String>,
    /// Told when a connection of its becomes the API's, for a door that limits how long that may take.
    pub through: Option<Box<dyn Fn() + Send + Sync>>,
    /// Its connection's place at the door, held until that is over, the API's too.
    pub place: Option<OwnedSemaphorePermit>,
    /// Cuts its connection, the API's too, where its door may.
    pub cut: Option<CancellationToken>,
    /// Its connection is over once this goes, the API's too.
    pub over: Option<DropGuard>,
}

/// One way in, by what it does its own way.
pub trait Door: Send + Sync + 'static {
    /// Whether a request is for this door: its Host, and its Origin where a browser sent one.
    fn addressed(&self, visitor: &Visitor, headers: &HeaderMap) -> bool;

    /// Answers an admitted request: the challenge, and whatever else is behind this door.
    fn answer(&self, asked: Asked) -> BoxFuture<'_, Result<Answer, Turned>>;

    /// Requests it answers at once, before it turns more away.
    fn at_once(&self) -> usize {
        16
    }

    /// What an upgrade to anything but the API is refused with.
    fn elsewhere(&self) -> StatusCode {
        StatusCode::FORBIDDEN
    }
}

/// A request a door answers.
pub struct Asked {
    pub head: Parts,
    body: Body,
    /// Whether its body is still to come.
    reading: Arc<std::sync::atomic::AtomicBool>,
}

impl Asked {
    /// Whether it asks this, by its method and its whole address.
    pub fn is(&self, method: &Method, path: &str) -> bool {
        self.head.method == *method && asks_for(&self.head, path)
    }

    /// Whether it says it sends JSON.
    pub fn sends_json(&self) -> bool {
        let said = text_of(&self.head.headers, &CONTENT_TYPE).unwrap_or_default();
        said.split(';').next() == Some("application/json")
    }

    /// What it sends, as JSON of at most [`MAX_BODY`].
    pub async fn body(self) -> Result<Value, Turned> {
        use std::sync::atomic::Ordering::Relaxed;
        let Self {
            mut body, reading, ..
        } = self;
        reading.store(true, Relaxed);
        let mut held = Vec::new();
        while let Some(frame) = body.frame().await {
            let Ok(data) = frame.map_err(|_| Turned::Off)?.into_data() else {
                continue;
            };
            if held.len() + data.len() > MAX_BODY {
                return Err(Turned::Off);
            }
            held.extend_from_slice(&data);
        }
        reading.store(false, Relaxed);
        let text = std::str::from_utf8(&held).map_err(|_| Turned::Away)?;
        serde_json::from_str(text).map_err(|_| Turned::Away)
    }
}

/// Whether a request's address is this, whole: its query too, and no address of elsewhere.
fn asks_for(head: &Parts, path: &str) -> bool {
    head.uri.authority().is_none() && head.uri.path_and_query().is_some_and(|asked| asked == path)
}

/// A header as text, the first where it is said twice, as Node has those only said once.
pub(crate) fn text_of<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// An answer in JSON, kept by nobody.
pub fn reply(status: StatusCode, value: &Value) -> Answer {
    let mut answer = Response::new(Full::new(Bytes::from(value.to_string())));
    *answer.status_mut() = status;
    let headers = answer.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    answer
}

/// A request refused, saying nothing of why.
pub fn turned_away() -> Answer {
    reply(
        StatusCode::FORBIDDEN,
        &json!({ "error": "ConnectionRefused" }),
    )
}

/// An upgrade refused by a status, rather than a connection dropped, which reads as a workspace that can't be reached.
fn refused(status: StatusCode) -> Answer {
    let mut answer = Response::new(Full::default());
    *answer.status_mut() = status;
    let headers = answer.headers_mut();
    headers.insert(CONNECTION, HeaderValue::from_static("close"));
    headers.insert(CONTENT_LENGTH, HeaderValue::from_static("0"));
    answer
}

/// Answers a device that asks to come in with what it is to sign.
pub async fn challenge(identities: &ClientIdentities, asked: Asked) -> Result<Answer, Turned> {
    let sent = asked.body().await?;
    let text = |name: &str| sent[name].as_str();
    let workspace = text("homeId").filter(|id| is_id(id, "home"));
    let device = text("deviceId")
        .filter(|id| is_id(id, "dev"))
        .ok_or(Turned::Away)?;
    if workspace != Some(identities.instance().workspace_id.as_str()) {
        return Err(Turned::Away);
    }
    let made = identities
        .challenge(device)
        .await
        .map_err(|_| Turned::Away)?;
    Ok(reply(StatusCode::OK, &made.sent()))
}

/// The paired device a request's proof is from, the proof spent.
pub async fn authenticate(
    identities: &ClientIdentities,
    headers: &HeaderMap,
) -> Result<ClientIdentity, Turned> {
    let proof = text_of(headers, &AUTHORIZATION).unwrap_or_default();
    let encoded = Some(proof)
        .filter(|proof| proof.len() <= MAX_PROOF)
        .and_then(|proof| proof.strip_prefix(PROOF));
    let read = encoded.and_then(|encoded| {
        let proof = URL_SAFE_NO_PAD.decode(encoded).ok()?;
        let proof: Value = serde_json::from_str(std::str::from_utf8(&proof).ok()?).ok()?;
        let signature = proof["signature"].as_str()?.to_owned();
        Some((Challenge::read(&proof["challenge"])?, signature))
    });
    let (challenge, signature) = read.ok_or(Turned::Away)?;
    let identity = identities.authenticate(&challenge, &signature).await;
    let identity = identity.map_err(|_| Turned::Away)?;
    // A paired window comes by a way of its own, never by a door others can knock at.
    if identity.role != ClientRole::Socket {
        return Err(Turned::Away);
    }
    identities
        .check(&identity)
        .await
        .map_err(|_| Turned::Away)?;
    Ok(identity)
}

/// What a doorway stands on.
pub struct Ground {
    pub identities: ClientIdentities,
    pub serves: Arc<dyn ServesApi>,
    pub clock: SharedClock,
    pub background: Background,
    /// Where the connections let in are served: closed, each of them is.
    pub scope: Scope,
}

/// A door with its own limits: what its server asks for each request.
pub struct Doorway<D> {
    pub door: D,
    on: Ground,
    limits: Limits,
    in_flight: Semaphore,
    /// The places on the API.
    places: Arc<Semaphore>,
}

impl<D: Door> Doorway<D> {
    pub fn new(door: D, on: Ground) -> Self {
        Self {
            in_flight: Semaphore::new(door.at_once()),
            places: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
            limits: Limits::default(),
            door,
            on,
        }
    }

    /// Answers a request of a visitor's: none where its connection is only to be let go of.
    pub async fn respond(
        &self,
        visitor: &Arc<Visitor>,
        mut request: Request<Body>,
    ) -> Option<Answer> {
        if asks_to_upgrade(request.headers()) {
            let mut upgrade = Some(hyper::upgrade::on(&mut request));
            let (head, _) = request.into_parts();
            let answer = self.upgrade(visitor, &head, &mut upgrade).await;
            if let Some(refused) = upgrade {
                self.finish(visitor.clone(), refused);
            }
            return Some(answer);
        }
        let (head, body) = request.into_parts();
        if !self.door.addressed(visitor, &head.headers) {
            return Some(turned_away());
        }
        let Ok(_here) = self.in_flight.try_acquire() else {
            return Some(turned_away());
        };
        if !self.admits(visitor) {
            let later = json!({ "error": "TryLater" });
            return Some(reply(StatusCode::TOO_MANY_REQUESTS, &later));
        }
        let reading = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let asked = Asked {
            head,
            body,
            reading: reading.clone(),
        };
        match self.within(self.door.answer(asked)).await {
            Some(Ok(answer)) => Some(answer),
            Some(Err(Turned::Off)) => None,
            // Stopped halfway through what it was sending.
            None if reading.load(std::sync::atomic::Ordering::Relaxed) => None,
            Some(Err(Turned::Away)) | None => Some(turned_away()),
        }
    }

    /// Sees the last of an answer go, where a connection wasn't to become something else: `hyper` gives the connection over
    /// all the same, the answer perhaps still on its way, and never ends it.
    fn finish(&self, visitor: Arc<Visitor>, refused: OnUpgrade) {
        let finishing = async move {
            let _held = visitor;
            let ending = async {
                if let Ok(connection) = refused.await {
                    // Gone already, where it can't be ended.
                    let _ = TokioIo::new(connection).shutdown().await;
                }
            };
            // The computer's own time, as the network is.
            let _ = tokio::time::timeout(WITHIN, ending).await;
        };
        let background = &self.on.background;
        background.run("a device turned away", &self.on.scope, |_| finishing);
    }

    fn admits(&self, visitor: &Visitor) -> bool {
        self.limits
            .admits(&visitor.client, self.on.clock.now_millis())
    }

    async fn within<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            done = work => Some(done),
            () = self.on.clock.sleep(WITHIN) => None,
        }
    }

    /// Takes a device onto the API, or turns it down with a status, so a phone can tell a refusal from a lost network.
    async fn upgrade(
        &self,
        visitor: &Arc<Visitor>,
        head: &Parts,
        upgrade: &mut Option<OnUpgrade>,
    ) -> Answer {
        if !self.door.addressed(visitor, &head.headers) {
            return refused(StatusCode::FORBIDDEN);
        }
        if head.method != Method::GET || !asks_for(head, "/v1/api") {
            return refused(self.door.elsewhere());
        }
        let full = StatusCode::SERVICE_UNAVAILABLE;
        let Ok(_here) = self.in_flight.try_acquire() else {
            return refused(full);
        };
        if self.places.available_permits() == 0 {
            return refused(full);
        }
        if !self.admits(visitor) {
            return refused(StatusCode::TOO_MANY_REQUESTS);
        }
        let identity = self.within(authenticate(&self.on.identities, &head.headers));
        let Some(Ok(identity)) = identity.await else {
            return refused(StatusCode::FORBIDDEN);
        };
        // Full by now: the device was let in, so it's told to come back, as at the door.
        let Ok(place) = self.places.clone().try_acquire_owned() else {
            return refused(full);
        };
        let answer = handshake(&head.headers);
        if answer.status() != StatusCode::SWITCHING_PROTOCOLS {
            return answer;
        }
        let Some(upgrade) = upgrade.take() else {
            return refused(full);
        };
        let first =
            json!({ "type": "Authenticated", "identity": identity, "apiVersion": API_VERSION });
        let (serves, clock) = (self.on.serves.clone(), self.on.clock.clone());
        let visitor = visitor.clone();
        let serving = async move {
            let _held = place;
            let (Ok(upgraded), Ok(first)) = (upgrade.await, wire::encode_json(&first)) else {
                return;
            };
            if let Some(through) = &visitor.through {
                through();
            }
            let carried = web_socket::carry(upgraded, clock, first, |incoming, outgoing| {
                serves.serve(identity, incoming, outgoing)
            });
            match &visitor.cut {
                None => carried.await,
                Some(cut) => tokio::select! {
                    biased;
                    () = cut.cancelled() => {}
                    () = carried => {}
                },
            }
        };
        self.on
            .background
            .run("a device on the API", &self.on.scope, move |_| serving);
        answer
    }
}

/// Whether a request asks for its connection to become something else, as Node has it: it names what, and says so in
/// `Connection`.
fn asks_to_upgrade(headers: &HeaderMap) -> bool {
    let said = headers.get_all(CONNECTION).iter();
    headers.contains_key(UPGRADE)
        && (said.filter_map(|said| said.to_str().ok()))
            .flat_map(|said| said.split(','))
            .any(|said| said.trim().eq_ignore_ascii_case("upgrade"))
}

/// The WebSocket's own handshake, as `ws` answers it: taken, by its status, or refused by what of it is wrong.
fn handshake(headers: &HeaderMap) -> Answer {
    let wrong = |said: &'static str| {
        let mut answer = Response::new(Full::new(Bytes::from_static(said.as_bytes())));
        *answer.status_mut() = StatusCode::BAD_REQUEST;
        let headers = answer.headers_mut();
        headers.insert(CONNECTION, HeaderValue::from_static("close"));
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/html"));
        answer
    };
    let text = |name| text_of(headers, name).unwrap_or_default();
    if !text(&UPGRADE).eq_ignore_ascii_case("websocket") {
        return wrong("Invalid Upgrade header");
    }
    let key = text(&SEC_WEBSOCKET_KEY);
    let random = key.strip_suffix("==").filter(|random| random.len() == 22);
    let spelled = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/');
    if !random.is_some_and(|random| random.bytes().all(spelled)) {
        return wrong("Missing or invalid Sec-WebSocket-Key header");
    }
    if !matches!(text(&SEC_WEBSOCKET_VERSION), "13" | "8") {
        let mut answer = wrong("Missing or invalid Sec-WebSocket-Version header");
        let versions = HeaderValue::from_static("13, 8");
        answer.headers_mut().insert(SEC_WEBSOCKET_VERSION, versions);
        return answer;
    }
    let Ok(accepted) = HeaderValue::from_str(&derive_accept_key(key.as_bytes())) else {
        return refused(StatusCode::FORBIDDEN);
    };
    let mut answer = Response::new(Full::default());
    *answer.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    let said = answer.headers_mut();
    said.insert(UPGRADE, HeaderValue::from_static("websocket"));
    said.insert(CONNECTION, HeaderValue::from_static("Upgrade"));
    said.insert(SEC_WEBSOCKET_ACCEPT, accepted);
    // The first it offers, where it offers any.
    let offered = text(&SEC_WEBSOCKET_PROTOCOL).split(',').next();
    let offered = offered.map(str::trim).filter(|offered| !offered.is_empty());
    if let Some(offered) = offered.and_then(|offered| HeaderValue::from_str(offered).ok()) {
        said.insert(SEC_WEBSOCKET_PROTOCOL, offered);
    }
    answer
}
