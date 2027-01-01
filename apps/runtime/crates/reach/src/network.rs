//! The workspace's own HTTPS listener (`listenNetworkApi`, packages/runtime/src/api/clients/networkApi.ts): what a device on
//! its network pairs by and comes in by. Behind it are the workspace's info, pairing and the API. Its certificate can be
//! made again as it serves, from the same key alone, so every device's pin still holds.

use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SharedClock;
use althar_wire::API_VERSION;
use futures_util::future::BoxFuture;
use hyper::header::{CONNECTION, HOST, HeaderMap, HeaderValue, ORIGIN};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use rustls::ServerConfig;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio_rustls::TlsAcceptor;
use url::Url;

use crate::approvals::security_keys::{ConfirmedBy, Confirming, SecurityKeys, Served as Confirmed};
use crate::certificates::{CertificateError, Served};
use crate::door::{
    Answer, Asked, Door, Doorway, Ground, MAX_BODY, ServesApi, Turned, Visitor, challenge, reply,
    text_of,
};
use crate::identities::ClientIdentities;
use crate::pairings::{Claim, DevicePairings, PhoneReach};

/// Connections held at once: more are let go of as they come.
const MAX_SOCKETS: usize = 64;
/// Requests one connection may make, before it is to be made again.
const REQUESTS_EACH: u32 = 100;
const MAX_HEADERS: usize = 32;
/// For a connection's TLS, and for a request's head.
const WITHIN: Duration = Duration::from_secs(10);

/// Why the listener isn't open, or doesn't serve a certificate.
#[derive(Debug, thiserror::Error)]
pub enum NotListening {
    #[error("the address devices are told isn't an HTTPS one alone")]
    Origin,
    /// They are for a workspace at an HTTPS address by a name, one for each device.
    #[error("the security keys installed can't confirm anything at this address")]
    Keys,
    #[error(transparent)]
    Certificate(#[from] CertificateError),
    #[error("the certificate can't be served: {0}")]
    Tls(#[from] rustls::Error),
    /// Another key would turn every device paired away.
    #[error("the certificate made again is of another key")]
    AnotherKey,
    #[error("the port can't be listened on: {0}")]
    Port(#[from] io::Error),
}

/// What the workspace's listener opens with.
pub struct NetworkOptions {
    /// Where devices are told to reach it: `https://`, a name or an address, and a port, where 0 is the one it is given.
    pub origin: String,
    pub address: SocketAddr,
    pub served: Served,
    /// The Althar this is, which anyone who can reach it may ask.
    pub version: String,
    /// The security keys its devices' answers to permissions are confirmed with, where its administrator installed any.
    pub confirmed_by: Option<ConfirmedBy>,
}

/// What the listener stands on.
#[derive(Clone)]
pub struct Listens {
    pub identities: ClientIdentities,
    pub pairings: DevicePairings,
    pub serves: Arc<dyn ServesApi>,
    pub clock: SharedClock,
    pub background: Background,
}

/// An HTTPS origin and nothing else, as JavaScript's `URL` reads one (`httpsOrigin`).
pub fn https_origin(given: &str) -> Option<Url> {
    let strange = |one: char| one.is_whitespace() || one < ' ' || one == '\u{7f}';
    if given.encode_utf16().count() > 2048 || given.chars().any(strange) {
        return None;
    }
    let url = Url::parse(given).ok()?;
    let bare = url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().unwrap_or_default().is_empty()
        && url.fragment().unwrap_or_default().is_empty();
    (url.scheme() == "https" && bare).then_some(url)
}

/// A URL's origin, and its host with its port where it isn't HTTPS's own.
fn said(url: &Url) -> (String, String) {
    let origin = url.origin().ascii_serialization();
    let host = origin.trim_start_matches("https://").to_owned();
    (origin, host)
}

/// How the listener proves its certificate: from TLS 1.2 on, HTTP/1.1 alone.
pub(crate) fn tls_config(served: &Served) -> Result<Arc<ServerConfig>, NotListening> {
    let (chain, key) = served.read()?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])?
        .with_no_client_auth()
        .with_single_cert(chain, key)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// The listener's own door.
struct OwnNetwork {
    identities: ClientIdentities,
    pairings: DevicePairings,
    origin: String,
    host: String,
    version: String,
    confirming: Option<Confirming>,
}

impl Door for OwnNetwork {
    fn addressed(&self, _: &Visitor, headers: &HeaderMap) -> bool {
        let host = text_of(headers, &HOST).is_some_and(|host| host.to_lowercase() == self.host);
        let mut origins = headers.get_all(ORIGIN).iter();
        host && origins.all(|origin| origin.as_bytes() == self.origin.as_bytes())
    }

    fn answer(&self, asked: Asked) -> BoxFuture<'_, Result<Answer, Turned>> {
        Box::pin(async move {
            let instance = self.identities.instance();
            if asked.is(&Method::GET, "/v1/info") {
                let info = json!({
                    "homeId": instance.workspace_id,
                    "hostDeviceId": instance.device_id,
                    "apiVersion": API_VERSION,
                    "version": self.version,
                });
                return Ok(reply(StatusCode::OK, &info));
            }
            if let Some(page) = self.confirming.as_ref().and_then(|keys| keys.page(&asked)) {
                return page;
            }
            if asked.head.method != Method::POST || !asked.sends_json() {
                return Err(Turned::Away);
            }
            let asked = match &self.confirming {
                None => asked,
                Some(keys) => match keys.answer(asked).await {
                    Confirmed::Answered(answer) => return answer,
                    Confirmed::Not(asked) => asked,
                },
            };
            if asked.is(&Method::POST, "/v1/connections/challenge") {
                return challenge(&self.identities, asked).await;
            }
            if asked.is(&Method::POST, "/v1/pairing/complete") {
                let claim = Claim::read(&asked.body().await?).ok_or(Turned::Away)?;
                let device = self.pairings.complete(claim).await;
                let device = device.map_err(|_| Turned::Away)?;
                let paired = json!({
                    "homeId": instance.workspace_id,
                    "apiVersion": API_VERSION,
                    "device": device,
                });
                return Ok(reply(StatusCode::OK, &paired));
            }
            Ok(reply(
                StatusCode::NOT_FOUND,
                &json!({ "error": "NotFound" }),
            ))
        })
    }
}

/// The workspace's listener, open until it is closed.
pub struct NetworkListener {
    port: u16,
    origin: String,
    pin: String,
    config: Arc<RwLock<Arc<ServerConfig>>>,
    pairings: DevicePairings,
    scope: Scope,
}

impl NetworkListener {
    /// Opens it, its work in `scope`: from then on pairing codes say where it answers and how it is trusted.
    pub async fn open(
        on: &Listens,
        scope: &Scope,
        options: NetworkOptions,
    ) -> Result<Self, NotListening> {
        let mut origin = https_origin(&options.origin).ok_or(NotListening::Origin)?;
        let trust = options.served.trust()?;
        let config = Arc::new(RwLock::new(tls_config(&options.served)?));
        let listener = TcpListener::bind(options.address).await?;
        let port = listener.local_addr()?.port();
        if options.address.port() == 0 && origin.port() == Some(0) {
            // An address with a host, as every HTTPS one is, takes a port.
            let _ = origin.set_port(Some(port));
        }
        let confirming = match options.confirmed_by {
            None => None,
            Some(ConfirmedBy {
                credentials,
                answers,
            }) => {
                let workspace_id = &on.identities.instance().workspace_id;
                let keys = SecurityKeys::new(workspace_id, &origin, credentials);
                Some(Confirming {
                    keys: keys.ok_or(NotListening::Keys)?,
                    answers,
                    identities: on.identities.clone(),
                    clock: on.clock.clone(),
                    origin: said(&origin).0,
                })
            }
        };
        let (origin, host) = said(&origin);
        let door = OwnNetwork {
            identities: on.identities.clone(),
            pairings: on.pairings.clone(),
            origin: origin.clone(),
            host,
            version: options.version,
            confirming,
        };
        let scope = scope.child();
        let doorway = Arc::new(Doorway::new(
            door,
            Ground {
                identities: on.identities.clone(),
                serves: on.serves.clone(),
                clock: on.clock.clone(),
                background: on.background.clone(),
                scope: scope.child(),
            },
        ));
        let (background, connections) = (on.background.clone(), scope.child());
        let serving = config.clone();
        let sockets = Arc::new(Semaphore::new(MAX_SOCKETS));
        on.background
            .run("the listener for devices", &scope, |looping| async move {
                loop {
                    match listener.accept().await {
                        Ok((socket, from)) => {
                            let Ok(place) = sockets.clone().try_acquire_owned() else {
                                continue;
                            };
                            let config = serving.read().unwrap_or_else(PoisonError::into_inner);
                            let tls = TlsAcceptor::from(config.clone());
                            drop(config);
                            let visitor = Visitor {
                                client: from.ip().to_string(),
                                name: None,
                                through: None,
                                place: Some(place),
                                cut: None,
                                over: None,
                            };
                            let answered = connection(doorway.clone(), tls, socket, visitor);
                            background.run("a device's connection", &connections, |_| answered);
                        }
                        // Out of files, or a device gone before it was let in: the next may do.
                        Err(error) => {
                            tracing::warn!(%error, "A device couldn't be let in");
                            looping.sleep(Duration::from_millis(100)).await;
                        }
                    }
                }
            });
        on.pairings.reachable(Some(PhoneReach {
            origin: origin.clone(),
            trust: trust.clone(),
        }));
        Ok(Self {
            port,
            origin,
            pin: trust.key_pin,
            config,
            pairings: on.pairings.clone(),
            scope,
        })
    }

    /// The port it answers on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Serves a certificate made again, of the same key alone, to every connection from now on, those open keeping theirs; and
    /// pairing codes carry it.
    pub fn use_certificate(&self, served: &Served) -> Result<(), NotListening> {
        let trust = served.trust()?;
        if trust.key_pin != self.pin {
            return Err(NotListening::AnotherKey);
        }
        let config = tls_config(served)?;
        *self.config.write().unwrap_or_else(PoisonError::into_inner) = config;
        self.pairings.reachable(Some(PhoneReach {
            origin: self.origin.clone(),
            trust,
        }));
        Ok(())
    }

    /// Stops it: no code says it answers any more, and every connection it let in is cut.
    pub async fn close(self) {
        self.pairings.reachable(None);
        self.scope.close().await;
    }
}

/// One connection to the listener: its TLS, then its requests.
async fn connection(
    doorway: Arc<Doorway<OwnNetwork>>,
    tls: TlsAcceptor,
    socket: TcpStream,
    visitor: Visitor,
) {
    let _ = socket.set_nodelay(true);
    if let Ok(Ok(socket)) = tokio::time::timeout(WITHIN, tls.accept(socket)).await {
        requests(doorway, Arc::new(visitor), socket, REQUESTS_EACH).await;
    }
}

/// Answers one connection's requests, `most` of them, until it closes or becomes the API's.
pub(crate) async fn requests<D, S>(
    doorway: Arc<Doorway<D>>,
    visitor: Arc<Visitor>,
    socket: S,
    most: u32,
) where
    D: Door,
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let asked = AtomicU32::new(0);
    let answers = service_fn(|request| {
        let last = asked.fetch_add(1, Ordering::Relaxed) + 1 >= most;
        let (doorway, visitor) = (&doorway, &visitor);
        async move {
            let mut answer = doorway.respond(visitor, request).await.ok_or(LetGo)?;
            if last {
                let close = HeaderValue::from_static("close");
                answer.headers_mut().entry(CONNECTION).or_insert(close);
            }
            Ok::<_, LetGo>(answer)
        }
    });
    let served = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(WITHIN)
        .max_buf_size(MAX_BODY)
        .max_headers(MAX_HEADERS)
        .serve_connection(TokioIo::new(socket), answers)
        .with_upgrades();
    if let Err(error) = served.await {
        tracing::debug!(%error, "A device's connection ended");
    }
}

/// A connection let go of, nothing said.
#[derive(Debug, thiserror::Error)]
#[error("let go of")]
struct LetGo;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_is_https_and_nothing_else() {
        for (given, read) in [
            (
                "https://Mac.local:6769",
                Some(("https://mac.local:6769", "mac.local:6769")),
            ),
            (
                "https://mac.local:443/",
                Some(("https://mac.local", "mac.local")),
            ),
            ("https://[::1]:7", Some(("https://[::1]:7", "[::1]:7"))),
            ("http://mac.local", None),
            ("https://me@mac.local", None),
            ("https://mac.local/a", None),
            ("https://mac.local/?a", None),
            ("https://mac.local/#a", None),
            ("https://mac .local", None),
        ] {
            let said = https_origin(given).map(|url| said(&url));
            let read = read.map(|(origin, host)| (origin.to_owned(), host.to_owned()));
            assert_eq!(said, read, "{given}");
        }
    }
}
