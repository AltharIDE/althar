//! The port the workspace's workers connect to (`bindWorkerHandshake`, packages/worker-protocol/src/grpc/grpc.ts): mutual TLS,
//! where a worker's certificate must be of the workspace's own authority, then gRPC, whose every call asks the ledger who that
//! certificate is now. A connection that came some other way, as Althar's relay brings one, is taken as one on the port.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SharedClock;
use bytes::{Buf, BufMut, Bytes};
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::{RootCertStore, ServerConfig};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{Semaphore, mpsc};
use tokio_rustls::TlsAcceptor;
use tokio_stream::wrappers::ReceiverStream;
use tonic::codec::{Codec, DecodeBuf, Decoder, EncodeBuf, Encoder};
use tonic::server::{Grpc, StreamingService};
use tonic::{Request, Response, Status, Streaming};

use crate::exchange::{Exchanging, Ground, exchange, failed};
use crate::ledger::Ledger;
use crate::peer::{Peer, Standing};
use crate::port::bind;
use crate::protocol::{MOST_FRAME, wire};
use crate::runs::outbox::Outbox;
use crate::runs::pool::Pool;
use crate::runs::{previews, receive, tools};

/// How long a connection's TLS has.
const WITHIN: Duration = Duration::from_secs(10);
/// How many calls one connection has at once: a worker's runs, the stream that waits for one, its tools and previews.
const MOST_CALLS: u32 = 12;
/// How many connections are in their TLS at once: more are let go of as they come.
const MOST_ARRIVING: usize = 64;
/// How many frames wait to be written, before whoever says them waits.
const AHEAD: usize = 16;

/// Why the workers' port isn't open.
#[derive(Debug, thiserror::Error)]
pub enum NotOpen {
    #[error("the certificates can't be served")]
    Certificates,
    #[error(transparent)]
    Tls(#[from] rustls::Error),
    #[error(transparent)]
    Port(#[from] io::Error),
}

/// What the port serves, each PEM.
pub struct Serves<'a> {
    /// What a worker's certificate must be signed by.
    pub authority: &'a [u8],
    pub certificate: &'a [u8],
    pub key: &'a [u8],
}

/// What the port stands on.
pub struct Listens {
    pub workspace_id: String,
    pub ledger: Ledger,
    pub clock: SharedClock,
    pub background: Background,
    /// What gives its workers their runs.
    pub pool: Pool,
}

fn tls_config(serves: &Serves<'_>) -> Result<Arc<ServerConfig>, NotOpen> {
    let read = |pem: &[u8]| -> Result<Vec<CertificateDer<'static>>, NotOpen> {
        let all: Result<Vec<_>, _> = CertificateDer::pem_slice_iter(pem).collect();
        let all = all.map_err(|_| NotOpen::Certificates)?;
        match all.is_empty() {
            true => Err(NotOpen::Certificates),
            false => Ok(all),
        }
    };
    let mut roots = RootCertStore::empty();
    for authority in read(serves.authority)? {
        roots.add(authority)?;
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone());
    let verifier = verifier.build().map_err(|_| NotOpen::Certificates)?;
    let key = PrivateKeyDer::from_pem_slice(serves.key).map_err(|_| NotOpen::Certificates)?;
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])?
        .with_client_cert_verifier(verifier)
        .with_single_cert(read(serves.certificate)?, key)?;
    config.alpn_protocols = vec![b"h2".to_vec()];
    Ok(Arc::new(config))
}

struct Shared {
    on: Ground,
    tls: TlsAcceptor,
    background: Background,
    pool: Pool,
    /// What its connections run in.
    scope: Scope,
}

/// The workers' port, open until it is closed. Cloning it shares it.
#[derive(Clone)]
pub struct Listener {
    shared: Arc<Shared>,
    port: u16,
}

impl Listener {
    /// Opens it, its work in `scope`.
    pub async fn open(
        on: Listens,
        address: SocketAddr,
        serves: &Serves<'_>,
        scope: &Scope,
    ) -> Result<Self, NotOpen> {
        let tls = TlsAcceptor::from(tls_config(serves)?);
        let listener = bind(address)?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared {
            on: Ground {
                workspace_id: on.workspace_id.into(),
                ledger: on.ledger,
                clock: on.clock,
                exchanging: Exchanging::default(),
            },
            tls,
            background: on.background,
            pool: on.pool,
            scope: scope.child(),
        });
        let (own, arriving) = (shared.clone(), Arc::new(Semaphore::new(MOST_ARRIVING)));
        shared.background.run(
            "the listener for workers",
            &shared.scope,
            |looping| async move {
                loop {
                    match listener.accept().await {
                        Ok((socket, _)) => {
                            let Ok(place) = arriving.clone().try_acquire_owned() else {
                                continue;
                            };
                            let _ = TcpStream::set_nodelay(&socket, true);
                            own.serve(socket, move || drop(place));
                        }
                        // Out of files, or a worker gone before it was let in: the next may do.
                        Err(error) => {
                            tracing::warn!(%error, "A worker couldn't be let in");
                            looping.sleep(Duration::from_millis(100)).await;
                        }
                    }
                }
            },
        );
        Ok(Self { shared, port })
    }

    /// The port it answers on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Takes a connection that came some other way, its TLS not yet begun, and serves it until it closes, as long as the listener is
    /// open. `verified` is told once its TLS is through and its certificate is a worker's the workspace has now: one removed is still
    /// answered, that it was, but never told of so.
    pub fn serves<S>(
        &self,
        connection: S,
        verified: impl FnOnce() + Send + 'static,
    ) -> impl Future<Output = ()> + Send + 'static
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let shared = self.shared.clone();
        async move {
            let ledger = shared.on.ledger.clone();
            let is_known = |peer: &Peer| matches!(peer.enrolled(&ledger), Ok(Some(_)));
            if let Some((socket, peer)) = arrive(&shared.tls, connection).await {
                if is_known(&peer) {
                    verified();
                }
                shared.connection(socket, peer).await;
            }
        }
    }

    /// The same, on its own.
    pub fn inject<S>(&self, connection: S, verified: impl FnOnce() + Send + 'static)
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let Shared {
            background, scope, ..
        } = &*self.shared;
        let served = self.serves(connection, verified);
        background.run("a worker's connection", scope, |_| served);
    }

    /// Stops it, every connection it let in cut.
    pub async fn close(&self) {
        self.shared.scope.close().await;
    }
}

/// A connection through its TLS, and who it is.
async fn arrive<S>(
    tls: &TlsAcceptor,
    socket: S,
) -> Option<(impl AsyncRead + AsyncWrite + Unpin + Send + 'static, Peer)>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let socket = tokio::time::timeout(WITHIN, tls.accept(socket))
        .await
        .ok()?
        .ok()?;
    let certificate = socket.get_ref().1.peer_certificates()?.first()?;
    let peer = Peer::of(certificate);
    Some((socket, peer))
}

impl Shared {
    fn serve(self: &Arc<Self>, socket: TcpStream, arrived: impl FnOnce() + Send + 'static) {
        let own = self.clone();
        self.background
            .run("a worker's connection", &self.scope, |_| async move {
                let came = arrive(&own.tls, socket).await;
                arrived();
                if let Some((socket, peer)) = came {
                    own.connection(socket, peer).await;
                }
            });
    }

    /// One connection's calls, until it closes.
    async fn connection<S>(self: &Arc<Self>, socket: S, peer: Peer)
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        // What its calls run in ends with it.
        let scope = Arc::new(self.scope.child());
        let answers = service_fn(|request: http::Request<Incoming>| {
            let (own, peer, scope) = (self.clone(), peer.clone(), scope.clone());
            async move { Ok::<_, std::convert::Infallible>(own.answer(request, peer, scope).await) }
        });
        let served = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
            .timer(TokioTimer::new())
            .max_concurrent_streams(MOST_CALLS)
            .serve_connection(TokioIo::new(socket), answers);
        if let Err(error) = served.await {
            tracing::debug!(%error, "A worker's connection ended");
        }
        scope.close().await;
    }

    async fn answer(
        self: Arc<Self>,
        request: http::Request<Incoming>,
        peer: Peer,
        scope: Arc<Scope>,
    ) -> http::Response<tonic::body::Body> {
        let call = match request.uri().path().rsplit_once('/') {
            Some(("/althar.worker.v1.WorkerControlService", "Connect")) => Call::Exchange,
            Some(("/althar.worker.v1.WorkerControlService", "RunAgent")) => Call::Run,
            Some(("/althar.worker.v1.WorkerControlService", "AgentTools")) => Call::Tools,
            Some(("/althar.worker.v1.WorkerControlService", "AgentPreview")) => Call::Preview,
            _ => return Status::unimplemented("The workspace has no such call.").into_http(),
        };
        let connects = Connects {
            own: self,
            peer,
            scope,
            call,
        };
        Grpc::new(Raw)
            .max_decoding_message_size(MOST_FRAME)
            .max_encoding_message_size(MOST_FRAME)
            .streaming(connects, request)
            .await
    }
}

#[derive(Clone, Copy)]
enum Call {
    Exchange,
    Run,
    Tools,
    Preview,
}

struct Connects {
    own: Arc<Shared>,
    peer: Peer,
    /// Its connection's.
    scope: Arc<Scope>,
    call: Call,
}

impl StreamingService<Bytes> for Connects {
    type Response = Bytes;
    type ResponseStream = BoxStream<'static, Result<Bytes, Status>>;
    type Future = BoxFuture<'static, Result<Response<Self::ResponseStream>, Status>>;

    fn call(&mut self, request: Request<Streaming<Bytes>>) -> Self::Future {
        let (peer, frames) = (self.peer.clone(), request.into_inner());
        let (background, scope) = (&self.own.background, &self.scope);
        let pool = self.own.pool.clone();
        let (says, heard) = mpsc::channel(AHEAD);
        let mut said = ReceiverStream::new(heard).boxed();
        match self.call {
            Call::Exchange => {
                let held = exchange(self.own.on.clone(), peer, frames, says);
                background.run("a worker's exchange", scope, |_| held);
            }
            Call::Tools => {
                let carried = tools::serve(pool, peer, frames, says);
                background.run("a worker's tool connection", scope, |_| carried);
            }
            Call::Preview => {
                let carried = previews::serve(pool, peer, frames, says);
                background.run("a worker's preview", scope, |_| carried);
            }
            Call::Run => {
                let (out, frames_said) = Outbox::new();
                said = frames_said.boxed();
                let ledger = self.own.on.ledger.clone();
                background.run("a worker's agent stream", scope, |_| async move {
                    if is_let_in(&peer, &ledger, &out).await {
                        receive::serve(pool, peer, frames, out).await;
                    }
                });
            }
        }
        Box::pin(std::future::ready(Ok(Response::new(said))))
    }
}

/// Whether a stream's worker is one the workspace has now. One removed while it was away hears so in place of a hello, and takes
/// itself off its computer.
async fn is_let_in(peer: &Peer, ledger: &Ledger, out: &Outbox) -> bool {
    let standing = previews::asked(|| peer.standing(ledger)).await;
    let why = match standing {
        Ok(Standing::Enrolled(_)) => return true,
        Ok(Standing::Removed) => {
            let removed = wire::AgentWorkerRemoved {};
            // The first frame of its stream: it is always read.
            let _ = out.say(wire::agent_home_frame::Payload::Removed(removed));
            None
        }
        Ok(Standing::Unknown) => {
            let why = "The worker certificate is not enrolled";
            Some(Status::unauthenticated(why))
        }
        Err(error) => Some(failed(&error, "Could not check the worker certificate")),
    };
    out.end(why);
    false
}

/// Frames as their bytes: who may say what is asked before any is read as a message.
#[derive(Clone, Copy)]
struct Raw;

impl Codec for Raw {
    type Encode = Bytes;
    type Decode = Bytes;
    type Encoder = Self;
    type Decoder = Self;

    fn encoder(&mut self) -> Self {
        Self
    }

    fn decoder(&mut self) -> Self {
        Self
    }
}

impl Encoder for Raw {
    type Item = Bytes;
    type Error = Status;

    fn encode(&mut self, frame: Bytes, into: &mut EncodeBuf<'_>) -> Result<(), Status> {
        into.put(frame);
        Ok(())
    }
}

impl Decoder for Raw {
    type Item = Bytes;
    type Error = Status;

    fn decode(&mut self, from: &mut DecodeBuf<'_>) -> Result<Option<Bytes>, Status> {
        Ok(Some(from.copy_to_bytes(from.remaining())))
    }
}
