//! A home's link (PROTOCOL.md §3): TLS 1.3 to `link.<region>.<domain>`, a hello checked against the trust bundle
//! and bound to this TLS session by its proof, then HTTP/2 with the relay as the client, a control stream, and a
//! stream per client.
//!
//! A link is watched for as long as it lives. Two missed PING acknowledgements close it as dead. Its pass is
//! checked against the clock: six hours before `notAfter` the home is told `expiring`, and at `notAfter` the link
//! closes unless a renewed pass has arrived. A new trust bundle that revokes the pass, or drops its signing key,
//! closes it at once. A newer link for the home, here or on a peer, displaces it. When the node drains, the home is
//! told `draining`, no new streams open, and the ones in flight carry on until the node stops.

use std::{
    net::IpAddr,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use bytes::Bytes;
use h2::{Ping, PingPong, SendStream, client::SendRequest};
use http::{Method, Request, StatusCode};
use thiserror::Error;
use tokio::{
    io::AsyncWriteExt,
    net::TcpStream,
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, watch},
    task::JoinHandle,
    time::Instant,
};
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::{
    drain::Phase,
    frames::{self, FrameError, Hello, HomeMessage, Refusal, RelayMessage},
    h2io::{H2Reader, H2Writer},
    keys,
    limits::Admitted,
    metrics::Held,
    names::HomeId,
    node::Node,
    pass::{PassProblem, SignedPass},
    router::Holder,
    time::Timestamp,
    tls::{LINK_ALPN, Prefixed},
    trust::{Bundle, SigningKey},
};

/// What the link proof's signature is over, before the exported keying material.
pub const PROOF_DOMAIN: &[u8] = b"althar.relay-link.v1\n";
/// The exporter label the proof binds to (RFC 8446 §7.5).
pub const EXPORTER_LABEL: &[u8] = b"EXPORTER-althar-relay-link";
/// The control stream's `:authority`.
pub const CONTROL_AUTHORITY: &str = "control.althar-link:0";
/// A stream's receive window: 1 MiB carries 10 MB/s over a 100 ms round trip.
pub const STREAM_WINDOW: u32 = 1 << 20;
/// The connection's receive window, both ways.
pub const CONNECTION_WINDOW: u32 = 16 << 20;
/// The largest header block accepted from a home or a peer.
pub const MAX_HEADERS: u32 = 16 * 1024;

/// What the node has asked of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Serve.
    Serve,
    /// The node is going away.
    Drain,
    /// A newer link for the home authenticated at this time.
    Displace {
        /// When.
        at: Timestamp,
    },
}

/// A live link, as the router and client streams see it.
#[derive(Debug)]
pub struct LinkHandle {
    /// `lnk_` and 32 hex digits.
    pub id: String,
    /// The home it is for.
    pub home: HomeId,
    /// When it authenticated, in Unix milliseconds.
    pub epoch: i64,
    /// The home's address.
    pub address: IpAddr,
    sender: Mutex<Option<SendRequest<Bytes>>>,
    streams: Arc<Semaphore>,
    orders: watch::Sender<Order>,
    closed: CancellationToken,
}

/// A client's stream on a link, or to a peer: what the home sends, what it is sent, and a token that fires when
/// the link closes under it.
#[derive(Debug)]
pub struct Tunnel {
    /// What the home sends.
    pub reader: H2Reader,
    /// What the home is sent.
    pub writer: H2Writer,
    /// Fires when the link closes.
    pub closed: CancellationToken,
    _permit: Option<OwnedSemaphorePermit>,
}

impl Tunnel {
    /// A tunnel over a stream, bound to `closed`, holding `permit` while it lives.
    pub fn new(
        reader: H2Reader,
        writer: H2Writer,
        closed: CancellationToken,
        permit: Option<OwnedSemaphorePermit>,
    ) -> Self {
        Self {
            reader,
            writer,
            closed,
            _permit: permit,
        }
    }
}

/// Why a client's stream couldn't be opened.
#[derive(Debug, Error)]
pub enum OpenError {
    /// The home already has as many open streams as it may.
    #[error("the home has as many open streams as it may")]
    Busy,
    /// The link, or the peer, is closing or gone.
    #[error("the link is closed")]
    Closed,
    /// The home, or the peer, answered with a status other than 200.
    #[error("refused with {0}")]
    Refused(StatusCode),
    /// No answer in time.
    #[error("no answer in time")]
    Timeout,
    /// HTTP/2 failed.
    #[error(transparent)]
    Failed(#[from] h2::Error),
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl LinkHandle {
    /// Opens a client's stream (§3.5): `CONNECT` to `authority` with the client's address and the node it reached,
    /// answered `200` within `within`.
    pub async fn open(
        &self,
        client: IpAddr,
        via: &str,
        authority: &str,
        within: Duration,
    ) -> Result<Tunnel, OpenError> {
        let permit = self
            .streams
            .clone()
            .try_acquire_owned()
            .map_err(|_| OpenError::Busy)?;
        let sender = lock(&self.sender).clone().ok_or(OpenError::Closed)?;
        let request = Request::builder()
            .method(Method::CONNECT)
            .uri(authority)
            .header("althar-client", client.to_canonical().to_string())
            .header("althar-relay-node", via)
            .body(())
            .map_err(|_| OpenError::Closed)?;
        let (response, send) = tokio::time::timeout(within, async {
            let mut sender = sender.ready().await?;
            let (response, send) = sender.send_request(request, false)?;
            Ok::<_, OpenError>((response.await?, send))
        })
        .await
        .map_err(|_| OpenError::Timeout)??;
        if response.status() != StatusCode::OK {
            // Dropping the stream resets it.
            return Err(OpenError::Refused(response.status()));
        }
        Ok(Tunnel::new(
            H2Reader::new(response.into_body()),
            H2Writer::new(send),
            self.closed.child_token(),
            Some(permit),
        ))
    }

    /// Tells the link the node is draining: `draining` to the home, and no new streams.
    pub fn drain(&self) {
        lock(&self.sender).take();
        self.orders.send_if_modified(|order| {
            let first = *order == Order::Serve;
            if first {
                *order = Order::Drain;
            }
            first
        });
    }

    /// Tells the link a newer one for its home authenticated at `at`, unless it was told to drain: that home is
    /// already linking elsewhere, and `displaced` would tell its person a key was copied.
    pub fn displace(&self, at: Timestamp) {
        self.orders.send_if_modified(|order| {
            let serving = *order != Order::Drain;
            if serving {
                *order = Order::Displace { at };
            }
            serving
        });
    }

    /// Who holds the home, as this node announces it.
    pub fn holder(&self, node: &str) -> Holder {
        Holder {
            node: node.to_owned(),
            link: self.id.clone(),
            epoch: self.epoch,
        }
    }

    /// Whether the link has closed.
    pub fn is_closed(&self) -> bool {
        self.closed.is_cancelled()
    }
}

/// Why a link's hello didn't end in a welcome.
#[derive(Debug, Error)]
enum Failure {
    #[error("TLS: {0}")]
    Tls(std::io::Error),
    #[error("no althar-link/1 ALPN")]
    Alpn,
    #[error("keying material: {0}")]
    Exporter(rustls::Error),
    #[error("hello: {0}")]
    Frame(#[from] FrameError),
    #[error("writing: {0}")]
    Write(std::io::Error),
    #[error("refused: {0}")]
    Refused(Refusal),
    #[error("no link id")]
    Random,
}

/// A hello the relay accepted.
struct Accepted {
    pass: SignedPass,
    id: String,
    epoch: i64,
    software: Option<String>,
}

/// Takes a connection whose ClientHello named the link (`first` is what was read of it), from `address`, and holds
/// the link for as long as it lives. `admitted` counts it against its address until its hello is decided.
pub async fn serve(
    node: Arc<Node>,
    socket: TcpStream,
    first: Vec<u8>,
    address: IpAddr,
    admitted: Admitted<IpAddr>,
) {
    let within = node.config.limits.link_hello;
    let handshake = tokio::time::timeout(within, handshake(&node, socket, first, address)).await;
    drop(admitted);
    let (tls, accepted) = match handshake {
        Ok(Ok(accepted)) => accepted,
        Ok(Err(Failure::Refused(_))) => return,
        Ok(Err(failure)) => {
            node.metrics.link_handshakes.get("failed").inc();
            debug!(%failure, "link hello failed");
            return;
        }
        Err(_) => {
            node.metrics.link_handshakes.get("failed").inc();
            debug!("link hello timed out");
            return;
        }
    };
    node.metrics.link_handshakes.get("welcome").inc();
    run(node, tls, accepted, address).await;
}

async fn handshake(
    node: &Node,
    socket: TcpStream,
    first: Vec<u8>,
    address: IpAddr,
) -> Result<(TlsStream<Prefixed<TcpStream>>, Accepted), Failure> {
    let acceptor = TlsAcceptor::from(node.link_tls.clone());
    let mut tls = acceptor
        .accept(Prefixed::new(first, socket))
        .await
        .map_err(Failure::Tls)?;
    let connection = tls.get_ref().1;
    // rustls answers a list without althar-link/1 with an alert; a hello with no list at all gets this far.
    if connection.alpn_protocol() != Some(LINK_ALPN) {
        return Err(Failure::Alpn);
    }
    let exporter = connection
        .export_keying_material([0u8; 32], EXPORTER_LABEL, None)
        .map_err(Failure::Exporter)?;
    frames::read_preamble(&mut tls).await?;
    let hello = Hello::from_payload(&frames::read(&mut tls).await?)?;
    let checked = check(node, &hello, &exporter);
    let pass = match checked {
        Ok(pass) => pass,
        Err((refusal, detail)) => {
            node.metrics.link_handshakes.get(refusal.as_str()).inc();
            info!(%refusal, detail, address = %address, "link refused");
            let frame = RelayMessage::Refused { reason: refusal }.frame();
            // Best effort: the home may already be gone, and the link closes either way.
            let _ = async {
                tls.write_all(&frame).await?;
                tls.shutdown().await
            }
            .await;
            return Err(Failure::Refused(refusal));
        }
    };
    let id = keys::random_id("lnk_").ok_or(Failure::Random)?;
    let epoch = node.router.next_epoch(node.clock.now().millis());
    let welcome = RelayMessage::Welcome {
        protocol: 1,
        link: id.clone(),
        node: node.config.node.clone(),
        // Homes take 1 to 300.
        ping_seconds: node.config.timings.ping.as_secs().clamp(1, 300),
    };
    tls.write_all(&welcome.frame())
        .await
        .map_err(Failure::Write)?;
    tls.flush().await.map_err(Failure::Write)?;
    Ok((
        tls,
        Accepted {
            pass,
            id,
            epoch,
            software: hello.software,
        },
    ))
}

/// Checks a hello in PROTOCOL.md §3.2's order, then whether the node has room.
fn check(
    node: &Node,
    hello: &Hello,
    exporter: &[u8; 32],
) -> Result<SignedPass, (Refusal, &'static str)> {
    if !hello.protocols.contains(&1) {
        return Err((Refusal::Protocol, "no protocol 1"));
    }
    let now = node.clock.now();
    let bundle = node
        .trust
        .current(now)
        .ok_or((Refusal::Trust, "no current trust bundle"))?;
    let pass =
        SignedPass::from_json(hello.pass.get()).map_err(|_| (Refusal::Pass, "malformed pass"))?;
    pass.check(&bundle, now, &node.config.region)
        .map_err(|problem| (refusal(problem), problem_detail(problem)))?;
    let proof = keys::signature(&hello.proof).ok_or((Refusal::Proof, "malformed proof"))?;
    let mut message = PROOF_DOMAIN.to_vec();
    message.extend_from_slice(exporter);
    if !keys::verify(&pass.pass.key, &message, &proof) {
        return Err((Refusal::Proof, "proof doesn't verify"));
    }
    // A node that is leaving would tell a new link `draining` within seconds, which a home counts as a lost link:
    // better it links elsewhere now. Clients are still taken in the grace period; links aren't.
    if node.lifecycle.phase() >= Phase::Leaving {
        return Err((Refusal::Busy, "leaving"));
    }
    // A home linking again replaces its own link, so it takes no more room.
    if node.router.count() >= node.config.limits.max_links
        && node.router.local(&pass.pass.home).is_none()
    {
        return Err((Refusal::Busy, "at max_links"));
    }
    Ok(pass)
}

/// The reason a home is told for what's wrong with its pass.
pub fn refusal(problem: PassProblem) -> Refusal {
    match problem {
        PassProblem::Expired => Refusal::Expired,
        PassProblem::Revoked => Refusal::Revoked,
        PassProblem::Region => Refusal::Region,
        PassProblem::Malformed(_)
        | PassProblem::UnknownKey
        | PassProblem::KeyWindow
        | PassProblem::Signature
        | PassProblem::NotYetValid => Refusal::Pass,
    }
}

fn problem_detail(problem: PassProblem) -> &'static str {
    match problem {
        PassProblem::Malformed(field) => field,
        PassProblem::UnknownKey => "unknown kid",
        PassProblem::KeyWindow => "issued outside its key's window",
        PassProblem::Signature => "bad signature",
        PassProblem::NotYetValid => "not valid yet",
        PassProblem::Expired => "expired",
        PassProblem::Revoked => "revoked",
        PassProblem::Region => "region not listed",
    }
}

/// How a link ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// The home closed it, or its control stream ended.
    Closed,
    /// No PING acknowledgement for two intervals.
    Dead,
    /// The pass reached `notAfter` with no renewal.
    Expired,
    /// The trust bundle revoked the pass.
    Revoked,
    /// The trust bundle no longer vouches for the pass's signature.
    Pass,
    /// A newer link for the home authenticated at this time.
    Displaced(Timestamp),
    /// The home sent far more control messages than it has reason to.
    Misbehaved,
    /// The node stopped.
    Stopped,
}

impl End {
    fn reason(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Dead => "dead",
            Self::Expired => "expired",
            Self::Revoked => "revoked",
            Self::Pass => "pass",
            Self::Displaced(_) => "displaced",
            Self::Misbehaved => "misbehaved",
            Self::Stopped => "drain",
        }
    }

    /// The control frame the home is told last, if any.
    fn last_word(self) -> Option<RelayMessage> {
        match self {
            Self::Expired => Some(RelayMessage::Refused {
                reason: Refusal::Expired,
            }),
            Self::Revoked => Some(RelayMessage::Refused {
                reason: Refusal::Revoked,
            }),
            Self::Pass => Some(RelayMessage::Refused {
                reason: Refusal::Pass,
            }),
            Self::Displaced(at) => Some(RelayMessage::Displaced { at: at.to_string() }),
            Self::Closed | Self::Dead | Self::Misbehaved | Self::Stopped => None,
        }
    }
}

/// HTTP/2's connection, polled by a task of its own until it ends or is killed.
struct Driver {
    task: Option<JoinHandle<Result<(), h2::Error>>>,
    kill: CancellationToken,
}

impl Driver {
    fn spawn<T>(mut connection: h2::client::Connection<T, Bytes>) -> Self
    where
        T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        let kill = CancellationToken::new();
        let task = tokio::spawn({
            let kill = kill.clone();
            async move {
                tokio::select! {
                    result = &mut connection => result,
                    () = kill.cancelled() => Ok(()),
                }
            }
        });
        Self {
            task: Some(task),
            kill,
        }
    }

    /// Resolves when the connection ends; never, once it has said so.
    async fn ended(&mut self) -> Result<(), String> {
        let Some(task) = self.task.as_mut() else {
            return std::future::pending().await;
        };
        let result = task.await;
        self.task = None;
        match result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(error.to_string()),
            Err(error) => Err(error.to_string()),
        }
    }

    /// Lets the connection end on its own for up to `grace`, then drops it.
    async fn close(mut self, grace: Duration) {
        if let Some(task) = self.task.as_mut()
            && tokio::time::timeout(grace, task).await.is_ok()
        {
            self.task = None;
        }
        self.kill.cancel();
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

async fn run(
    node: Arc<Node>,
    tls: TlsStream<Prefixed<TcpStream>>,
    accepted: Accepted,
    address: IpAddr,
) {
    let started = start_http2(tls, node.config.limits.link_hello).await;
    let (sender, ping_pong, mut driver, control) = match started {
        Ok(started) => started,
        Err(error) => {
            debug!(link = %accepted.id, %error, "the link's HTTP/2 didn't start");
            node.metrics.link_closes.get("closed").inc();
            return;
        }
    };
    let (control_reader, control_writer) = control;
    let handle = Arc::new(LinkHandle {
        id: accepted.id,
        home: accepted.pass.pass.home,
        epoch: accepted.epoch,
        address,
        sender: Mutex::new(Some(sender)),
        streams: Arc::new(Semaphore::new(node.config.limits.streams_per_home)),
        orders: watch::Sender::new(Order::Serve),
        closed: CancellationToken::new(),
    });
    let _held = Held::on(&node.metrics.links);
    let registered = node.router.register(handle.clone());
    let at = Timestamp::from_millis(handle.epoch);
    if let Some(older) = registered.displaced {
        warn!(
            home = %handle.home,
            link = %handle.id,
            address = %handle.address,
            displaced = %older.id,
            displaced_address = %older.address,
            security = true,
            "a newer link for this home displaced an older one: two homes may hold one relay key",
        );
        if node.lifecycle.phase() < Phase::Draining {
            older.displace(at);
        }
    }
    if let Some(newer) = registered.superseded_by {
        warn!(home = %handle.home, link = %handle.id, newer_node = %newer.node, newer = %newer.link, security = true,
            "a newer link for this home already holds it elsewhere");
        handle.displace(Timestamp::from_millis(newer.epoch));
    } else if let Some(mesh) = &node.mesh {
        mesh.announce(&node, handle.home, handle.holder(&node.config.node));
    }
    if node.lifecycle.phase() >= Phase::Draining {
        handle.drain();
    }
    info!(
        home = %handle.home,
        link = %handle.id,
        address = %handle.address,
        software = accepted.software.as_deref().unwrap_or("-"),
        not_after = %accepted.pass.pass.not_after,
        "link up",
    );
    let opened = Instant::now();
    let mut supervisor = Supervisor {
        node: node.clone(),
        handle: handle.clone(),
        // The hello's pass was just checked against the bundle held; its key stands until a bundle changes it.
        verified_with: node
            .trust
            .held()
            .and_then(|bundle| bundle.key(&accepted.pass.kid).cloned()),
        pass: accepted.pass,
        control: control_writer,
        expiring_sent: false,
        last_renewal: None,
        draining: false,
        messages: 0,
        window_start: Instant::now(),
    };
    let (messages, reader) = read_control(control_reader);
    let end = supervisor
        .watch(
            messages,
            liveness(ping_pong, node.config.timings.ping),
            &mut driver,
        )
        .await;
    close(&node, &handle, supervisor.control, end, driver, reader).await;
    node.metrics.link_closes.get(end.reason()).inc();
    info!(
        home = %handle.home,
        link = %handle.id,
        reason = end.reason(),
        seconds = opened.elapsed().as_secs(),
        "link closed",
    );
}

type Control = (H2Reader, SendStream<Bytes>);

/// Starts HTTP/2 as the client (§3.3) and opens the control stream (§3.4), each within `within`. On failure the
/// connection is dropped, never left running.
async fn start_http2(
    tls: TlsStream<Prefixed<TcpStream>>,
    within: Duration,
) -> Result<(SendRequest<Bytes>, PingPong, Driver, Control), OpenError> {
    let handshake = h2::client::Builder::new()
        .initial_window_size(STREAM_WINDOW)
        .initial_connection_window_size(CONNECTION_WINDOW)
        .max_header_list_size(MAX_HEADERS)
        .enable_push(false)
        .handshake::<_, Bytes>(tls);
    let (sender, mut connection) = tokio::time::timeout(within, handshake)
        .await
        .map_err(|_| OpenError::Timeout)??;
    let ping_pong = connection.ping_pong().ok_or(OpenError::Closed)?;
    let driver = Driver::spawn(connection);
    let control = tokio::time::timeout(within, async {
        let mut ready = sender.clone().ready().await?;
        let request = Request::builder()
            .method(Method::CONNECT)
            .uri(CONTROL_AUTHORITY)
            .body(())
            .map_err(|_| OpenError::Closed)?;
        let (response, send) = ready.send_request(request, false)?;
        let response = response.await?;
        if response.status() != StatusCode::OK {
            return Err(OpenError::Refused(response.status()));
        }
        Ok((H2Reader::new(response.into_body()), send))
    })
    .await
    .unwrap_or(Err(OpenError::Timeout));
    match control {
        Ok(control) => Ok((sender, ping_pong, driver, control)),
        Err(error) => {
            driver.close(Duration::ZERO).await;
            Err(error)
        }
    }
}

/// Reads the home's control frames in a task of its own, since a frame half-read can't be put back: each whole
/// message, or the error that ends the stream, arrives on the channel.
fn read_control(
    mut reader: H2Reader,
) -> (
    mpsc::Receiver<Result<HomeMessage, FrameError>>,
    JoinHandle<()>,
) {
    let (sender, receiver) = mpsc::channel(4);
    let task = tokio::spawn(async move {
        loop {
            let message = match frames::read(&mut reader).await {
                Ok(payload) => HomeMessage::from_payload(&payload),
                Err(error) => Err(error),
            };
            let last = message.is_err();
            if sender.send(message).await.is_err() || last {
                return;
            }
        }
    });
    (receiver, task)
}

/// Sends a PING every `every`, and resolves when one goes unacknowledged for two intervals (§3.6).
pub(crate) async fn liveness(mut ping_pong: PingPong, every: Duration) {
    let mut acknowledged = Instant::now();
    loop {
        tokio::time::sleep_until(acknowledged + every).await;
        let answered =
            tokio::time::timeout_at(acknowledged + every * 2, ping_pong.ping(Ping::opaque())).await;
        match answered {
            Ok(Ok(_)) => acknowledged = Instant::now(),
            _ => return,
        }
    }
}

/// The most control messages a home may send in a minute; past it, the link closes.
const MAX_CONTROL_MESSAGES: u32 = 120;

struct Supervisor {
    node: Arc<Node>,
    handle: Arc<LinkHandle>,
    pass: SignedPass,
    /// The signing key the pass was last checked against; a new bundle that still holds it needs no new check.
    verified_with: Option<SigningKey>,
    control: SendStream<Bytes>,
    expiring_sent: bool,
    last_renewal: Option<Instant>,
    draining: bool,
    /// Control messages since `window_start`, which a minute's passing resets.
    messages: u32,
    window_start: Instant,
}

impl Supervisor {
    fn send(&mut self, message: &RelayMessage) {
        // A control frame is small and rare; flow control is left to HTTP/2's own buffering. If the stream is
        // gone, the link is ending and the reader will say so.
        let _ = self.control.send_data(Bytes::from(message.frame()), false);
    }

    /// Counts a control message; false once the home has sent more this minute than it has any reason to.
    fn count_message(&mut self) -> bool {
        if self.window_start.elapsed() >= Duration::from_secs(60) {
            self.window_start = Instant::now();
            self.messages = 0;
        }
        self.messages += 1;
        self.messages <= MAX_CONTROL_MESSAGES
    }

    /// Checks the pass against a new bundle: revoked, or no longer vouched for by a signing key. The signature is
    /// checked again only when the bundle's key for the pass's `kid` changed, so a bundle that adds a revocation
    /// costs a link a hash look-up, not a signature check.
    fn recheck(&mut self, bundle: Option<Arc<Bundle>>) -> Option<End> {
        let bundle = bundle?;
        if self.pass.revoked(&bundle) {
            return Some(End::Revoked);
        }
        let key = bundle.key(&self.pass.kid);
        if key.is_some() && key == self.verified_with.as_ref() {
            return None;
        }
        match self.pass.check_signature(&bundle) {
            Ok(()) => {
                self.verified_with = key.cloned();
                None
            }
            Err(_) => Some(End::Pass),
        }
    }

    async fn watch(
        &mut self,
        mut messages: mpsc::Receiver<Result<HomeMessage, FrameError>>,
        liveness: impl std::future::Future<Output = ()>,
        driver: &mut Driver,
    ) -> End {
        let mut orders = self.handle.orders.subscribe();
        let mut trust = self.node.trust.subscribe();
        // The bundle may have changed since the hello was checked; this also notes the key that checked it.
        let current = trust.borrow_and_update().clone();
        if let Some(end) = self.recheck(current) {
            return end;
        }
        let (mut orders_open, mut trust_open) = (true, true);
        tokio::pin!(liveness);
        loop {
            if let Some(end) = self.check_window() {
                return end;
            }
            let wake = self.next_check();
            tokio::select! {
                message = messages.recv() => match message {
                    Some(Ok(_)) if !self.count_message() => {
                        warn!(link = %self.handle.id, "more control messages than a home sends; closed");
                        return End::Misbehaved;
                    }
                    Some(Ok(HomeMessage::Pass(raw))) => {
                        if let Some(end) = self.renew(raw.get()) {
                            return end;
                        }
                    }
                    Some(Ok(HomeMessage::Unknown(kind))) => debug!(link = %self.handle.id, kind, "unknown control message"),
                    Some(Err(error)) => {
                        debug!(link = %self.handle.id, %error, "control stream ended");
                        return End::Closed;
                    }
                    None => return End::Closed,
                },
                () = &mut liveness => return End::Dead,
                () = tokio::time::sleep(wake) => {}
                changed = orders.changed(), if orders_open => {
                    if changed.is_err() {
                        orders_open = false;
                        continue;
                    }
                    let order = *orders.borrow_and_update();
                    match order {
                        Order::Serve => {}
                        Order::Drain if !self.draining => {
                            self.draining = true;
                            self.send(&RelayMessage::Draining);
                        }
                        Order::Drain => {}
                        // A link already leaving with its node keeps its streams to the end; it is out of the
                        // routes either way.
                        Order::Displace { .. } if self.draining => {}
                        Order::Displace { at } => return End::Displaced(at),
                    }
                }
                changed = trust.changed(), if trust_open => {
                    if changed.is_err() {
                        trust_open = false;
                        continue;
                    }
                    let bundle = trust.borrow_and_update().clone();
                    if let Some(end) = self.recheck(bundle) {
                        return end;
                    }
                }
                result = driver.ended() => {
                    if let Err(error) = result {
                        debug!(link = %self.handle.id, %error, "the link's connection failed");
                    }
                    return End::Closed;
                }
                () = self.node.stop.cancelled() => return End::Stopped,
            }
        }
    }

    /// Ends the link at `notAfter`, and tells the home six hours before.
    fn check_window(&mut self) -> Option<End> {
        let now = self.node.clock.now();
        let not_after = self.pass.pass.not_after;
        if now >= not_after {
            return Some(End::Expired);
        }
        let warn_from = not_after.add_millis(-millis(self.node.config.timings.expiring));
        if !self.expiring_sent && now >= warn_from {
            self.expiring_sent = true;
            self.send(&RelayMessage::Expiring {
                not_after: not_after.to_string(),
            });
        }
        None
    }

    /// How long until the pass's window next needs looking at, no longer than the recheck interval, so a clock
    /// that steps is noticed.
    fn next_check(&self) -> Duration {
        let now = self.node.clock.now();
        let not_after = self.pass.pass.not_after;
        let next = if self.expiring_sent {
            not_after
        } else {
            not_after.add_millis(-millis(self.node.config.timings.expiring))
        };
        let wait = u64::try_from(next.millis().saturating_sub(now.millis())).unwrap_or(0);
        Duration::from_millis(wait).min(self.node.config.timings.pass_recheck)
    }

    /// A renewed pass (§3.4): the same home and key, checked as a hello's pass would be. One that fails is
    /// ignored, and the link ends when the old pass does, unless it is revoked: that ends it now.
    fn renew(&mut self, raw: &str) -> Option<End> {
        let now_instant = Instant::now();
        if self.last_renewal.is_some_and(|last| {
            now_instant.saturating_duration_since(last) < self.node.config.timings.renewal_spacing
        }) {
            debug!(link = %self.handle.id, "renewed pass too soon after the last; ignored");
            return None;
        }
        self.last_renewal = Some(now_instant);
        let now = self.node.clock.now();
        let Some(bundle) = self.node.trust.current(now) else {
            warn!(link = %self.handle.id, "no current trust bundle to check a renewed pass against");
            return None;
        };
        let renewed = match SignedPass::from_json(raw) {
            Ok(renewed) => renewed,
            Err(problem) => {
                warn!(link = %self.handle.id, %problem, "renewed pass ignored");
                return None;
            }
        };
        if renewed.pass.home != self.pass.pass.home || renewed.pass.key != self.pass.pass.key {
            warn!(link = %self.handle.id, "renewed pass is for another home or key; ignored");
            return None;
        }
        match renewed.check(&bundle, now, &self.node.config.region) {
            Ok(()) if renewed.pass.issued_at >= self.pass.pass.issued_at => {
                info!(link = %self.handle.id, not_after = %renewed.pass.not_after, "pass renewed");
                self.verified_with = bundle.key(&renewed.kid).cloned();
                self.pass = renewed;
                self.expiring_sent = false;
                None
            }
            Ok(()) => {
                debug!(link = %self.handle.id, "renewed pass is older than the one held; ignored");
                None
            }
            Err(PassProblem::Revoked) => Some(End::Revoked),
            Err(problem) => {
                warn!(link = %self.handle.id, %problem, "renewed pass ignored");
                None
            }
        }
    }
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

/// Closes a link: out of the routes, its client streams cancelled, the home told why where there is a word for
/// it, and the connection dropped once that has had a moment to go out.
async fn close(
    node: &Node,
    handle: &LinkHandle,
    mut control: SendStream<Bytes>,
    end: End,
    driver: Driver,
    reader: JoinHandle<()>,
) {
    node.router.unregister(&handle.home, &handle.id);
    lock(&handle.sender).take();
    handle.closed.cancel();
    let mut driver = driver;
    if let Some(word) = end.last_word() {
        let _ = control.send_data(Bytes::from(word.frame()), true);
        // The stream stays open while the frame goes out: h2 ends a connection with no streams left at once,
        // dropping whatever was still queued. The home closes on hearing it, or the grace runs out.
        let _ = tokio::time::timeout(node.config.timings.close_grace, driver.ended()).await;
    }
    reader.abort();
    drop(control);
    driver.close(Duration::ZERO).await;
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A handle for router tests: no connection behind it.
    pub(crate) fn handle(home: HomeId, id: &str, epoch: i64) -> Arc<LinkHandle> {
        Arc::new(LinkHandle {
            id: id.to_owned(),
            home,
            epoch,
            address: IpAddr::from([192, 0, 2, 1]),
            sender: Mutex::new(None),
            streams: Arc::new(Semaphore::new(1)),
            orders: watch::Sender::new(Order::Serve),
            closed: CancellationToken::new(),
        })
    }

    #[test]
    fn maps_each_pass_problem_to_the_reason_a_home_is_told() {
        assert_eq!(refusal(PassProblem::Expired), Refusal::Expired);
        assert_eq!(refusal(PassProblem::Revoked), Refusal::Revoked);
        assert_eq!(refusal(PassProblem::Region), Refusal::Region);
        for problem in [
            PassProblem::Malformed("key"),
            PassProblem::UnknownKey,
            PassProblem::KeyWindow,
            PassProblem::Signature,
            PassProblem::NotYetValid,
        ] {
            assert_eq!(refusal(problem), Refusal::Pass);
        }
    }

    #[tokio::test]
    async fn orders_a_link_to_drain_once_and_never_displaces_a_drained_one() {
        let id = HomeId::from_hex(&"ab".repeat(16)).unwrap_or_else(|| panic!("an id"));
        let serving = handle(id, "lnk_s", 1);
        serving.displace(Timestamp::from_millis(5));
        assert_eq!(
            *serving.orders.borrow(),
            Order::Displace {
                at: Timestamp::from_millis(5)
            }
        );
        let link = handle(id, "lnk_a", 1);
        let mut orders = link.orders.subscribe();
        link.drain();
        assert!(orders.has_changed().unwrap_or(false));
        assert_eq!(*orders.borrow_and_update(), Order::Drain);
        link.drain();
        assert!(!orders.has_changed().unwrap_or(true));
        // Its home is linking elsewhere already: being displaced there is expected, not news.
        link.displace(Timestamp::from_millis(5));
        assert!(!orders.has_changed().unwrap_or(true));
        assert_eq!(*orders.borrow(), Order::Drain);
        assert!(matches!(
            link.open(
                IpAddr::from([192, 0, 2, 9]),
                "eu-2",
                "x:443",
                Duration::from_secs(1)
            )
            .await,
            Err(OpenError::Closed)
        ));
        assert!(!link.is_closed());
    }
}
