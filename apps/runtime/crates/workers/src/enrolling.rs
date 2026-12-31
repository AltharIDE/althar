//! The port a machine without SSH enrolls on with a one-time code (`workerCodes`' `open`,
//! packages/runtime/src/api/workerWorkspace/codes.ts): HTTPS by the workspace's own certificate, open only while a code waits, and
//! answering one request alone, `POST /v1/workers/enroll`.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SharedClock;
use bytes::Bytes;
use http::header::{CACHE_CONTROL, CONTENT_TYPE};
use http::{HeaderValue, Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde_json::json;
use tokio::net::TcpStream;
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tokio_rustls::TlsAcceptor;

use crate::addresses::home_addresses;
use crate::authority::Authority;
use crate::codes::{Answer, Codes, Made};
use crate::port::bind;
use crate::{WorkersError, WorkersErrorCode};

/// How long a connection's TLS has, and each request's head.
const HEAD_WITHIN: Duration = Duration::from_secs(10);
/// How long a request has to come whole.
const BODY_WITHIN: Duration = Duration::from_secs(15);
/// The longest a request to enroll is.
const MOST_BODY: usize = 4096;
/// How many connections it has at once: more are let go of as they come.
const MOST_AT_ONCE: usize = 64;

/// The workspace's one-time codes, and the port they enroll on. Cloning it shares them.
#[derive(Clone)]
pub struct Enrolling(Arc<Shared>);

struct Shared {
    codes: Codes,
    /// The port it is on, where it is open.
    open: Mutex<Option<u16>>,
    tls: TlsAcceptor,
    /// The authority's certificate, DER: what a code carries.
    authority: Vec<u8>,
    /// The workers' own port.
    beside: u16,
    clock: SharedClock,
    background: Background,
    scope: Scope,
}

impl Enrolling {
    /// The port closed, no code made yet; it stays beside the workers' own where that is free. Its work is in `scope`.
    pub fn new(
        codes: Codes,
        authority: &Authority,
        beside: u16,
        background: Background,
        scope: &Scope,
    ) -> Option<Self> {
        let trusted = CertificateDer::from_pem_slice(authority.certificate().as_bytes()).ok()?;
        Some(Self(Arc::new(Shared {
            codes,
            open: Mutex::new(None),
            tls: TlsAcceptor::from(tls_config(authority)?),
            authority: trusted.to_vec(),
            beside,
            clock: background.clock().clone(),
            background,
            scope: scope.child(),
        })))
    }

    /// The ids of the codes a worker joined with, while each is kept.
    pub fn joined_with(&self, worker_id: &str) -> Vec<String> {
        self.0.codes.joined_with(worker_id)
    }

    /// A new one-time code, for a worker by this name: it opens the port it enrolls on until every code is over.
    pub async fn make(&self, name: &str) -> Result<Made, WorkersError> {
        // Held until the code is made, so the port isn't closed between.
        let mut open = self.0.open.lock().await;
        self.0.codes.may_make()?;
        let port = match *open {
            Some(port) => port,
            None => {
                let port = self.opened()?;
                *open = Some(port);
                port
            }
        };
        let addresses = home_addresses(port);
        self.0.codes.make(name, port, addresses, &self.0.authority)
    }

    fn opened(&self) -> Result<u16, WorkersError> {
        let every = |port| SocketAddr::from((Ipv6Addr::UNSPECIFIED, port));
        // Beside the workers' port where that is free, else wherever the system puts it: the code says which.
        let beside = self.0.beside.checked_add(1).map(|port| bind(every(port)));
        let listener = match beside {
            Some(Ok(listener)) => Ok(listener),
            _ => bind(every(0)),
        };
        let listening = listener.and_then(|listener| {
            let port = listener.local_addr()?.port();
            Ok((listener, port))
        });
        let (listener, port) = listening.map_err(|_| {
            let why = "The workspace couldn’t open a port for a worker to enroll on.";
            WorkersError::new(WorkersErrorCode::HostUnavailable, why)
        })?;
        let shared = self.0.clone();
        let (background, scope) = (&self.0.background, &self.0.scope);
        background.run("the port workers enroll on", scope, |looping| async move {
            let places = Arc::new(Semaphore::new(MOST_AT_ONCE));
            loop {
                tokio::select! {
                    let_in = listener.accept() => match let_in {
                        Ok((socket, from)) => {
                            let Ok(place) = places.clone().try_acquire_owned() else {
                                continue;
                            };
                            shared.serve(socket, from.ip().to_canonical(), place);
                        }
                        Err(error) => {
                            tracing::warn!(%error, "A machine couldn't be let in to enroll");
                            looping.sleep(Duration::from_millis(100)).await;
                        }
                    },
                    () = shared.is_over() => return,
                }
            }
        });
        Ok(port)
    }
}

impl Shared {
    /// Over once no code waits, the port then said to be closed: whoever hears so lets go of it.
    async fn is_over(&self) {
        loop {
            {
                let mut open = self.open.lock().await;
                if !self.codes.sweep() {
                    *open = None;
                    return;
                }
            }
            let left = self.codes.over_at().unwrap_or_default() - self.clock.now_millis();
            // One made or used meanwhile puts the end off: seen as this sleep ends.
            let left = u64::try_from(left).unwrap_or_default().max(1);
            self.clock.sleep(Duration::from_millis(left)).await;
        }
    }

    fn serve(self: &Arc<Self>, socket: TcpStream, from: IpAddr, place: OwnedSemaphorePermit) {
        let own = self.clone();
        let name = "a machine's connection to enroll";
        self.background.run(name, &self.scope, |_| async move {
            let _place = place;
            let arriving = tokio::time::timeout(HEAD_WITHIN, own.tls.accept(socket));
            let Ok(Ok(socket)) = arriving.await else {
                return;
            };
            let answers = service_fn(|request| own.respond(from, request));
            let served = http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(HEAD_WITHIN)
                .serve_connection(TokioIo::new(socket), answers);
            if let Err(error) = served.await {
                tracing::debug!(%error, "A machine's connection to enroll ended");
            }
        });
    }

    async fn respond(
        &self,
        from: IpAddr,
        request: Request<Incoming>,
    ) -> Result<Response<Full<Bytes>>, LetGo> {
        if request.method() != Method::POST || *request.uri() != "/v1/workers/enroll" {
            let body = json!({ "message": "Not found" });
            return Ok(reply(&Answer { status: 404, body }));
        }
        let body = Limited::new(request.into_body(), MOST_BODY).collect();
        // One too long or too slow is let go of, nothing said.
        let body = tokio::time::timeout(BODY_WITHIN, body).await;
        let body = body.map_err(|_| LetGo)?.map_err(|_| LetGo)?.to_bytes();
        let codes = self.codes.clone();
        // It signs a key, and writes the ledger.
        let answered =
            tokio::task::spawn_blocking(move || codes.answer(&from.to_string(), &body)).await;
        answered.map(|answer| reply(&answer)).map_err(|_| LetGo)
    }
}

/// A connection let go of, nothing said.
#[derive(Debug, thiserror::Error)]
#[error("let go of")]
struct LetGo;

fn reply(answer: &Answer) -> Response<Full<Bytes>> {
    let mut said = Response::new(Full::from(answer.body.to_string()));
    *said.status_mut() =
        StatusCode::from_u16(answer.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let headers = said.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    said
}

fn tls_config(authority: &Authority) -> Option<Arc<ServerConfig>> {
    let certificates = CertificateDer::pem_slice_iter(authority.serves.certificate.as_bytes());
    let certificates: Vec<_> = certificates.collect::<Result<_, _>>().ok()?;
    let key = PrivateKeyDer::from_pem_slice(authority.serves.key.as_bytes()).ok()?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .ok()?
        .with_no_client_auth()
        .with_single_cert(certificates, key)
        .ok()?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Some(Arc::new(config))
}
