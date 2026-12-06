//! Between the nodes of a region (PROTOCOL.md §7): TLS 1.3 with both sides' certificates from the region's private
//! authority, then HTTP/2. Each node keeps one connection to each peer it is configured with, and serves the
//! connections its peers keep to it.
//!
//! - `POST /v1/links` `{home, link, node, epoch}`: a link authenticated on the sender; an older one here is
//!   displaced. A node re-announces its links whenever a connection to a peer comes up, so a peer that restarted,
//!   or missed one while the connection was down, catches up.
//! - `GET /v1/homes/<hex>`: who holds a home, from the answering node's own links only, so no answer is hearsay.
//! - `CONNECT h-<home>.<region>.<domain>:443` (or `w-<home>…`, the door the client asked for) with `althar-client`:
//!   a client's connection carried to the node holding the home. That node never forwards it again, so a connection
//!   crosses the mesh at most once.
//!
//! A peer is known by its certificate's name, which must be a configured peer's, and an announcement must come
//! from the node it names. Peers are trusted to be the operator's own nodes; even so, what they send is bounded.

use std::{net::IpAddr, sync::Arc, time::Duration};

use bytes::{Bytes, BytesMut};
use h2::{PingPong, RecvStream, client::SendRequest, server::SendResponse};
use http::{Method, Request, Response, StatusCode};
use rustls::{ClientConfig, ServerConfig, pki_types::ServerName};
use serde::{Deserialize, Serialize};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{Semaphore, watch},
    task::JoinSet,
};
use tokio_rustls::{TlsAcceptor, TlsConnector};
use tracing::{debug, info, warn};

use crate::{
    config::MeshSettings,
    drain::Phase,
    h2io::{H2Reader, H2Writer},
    keys,
    limits::{Admitted, client_key},
    link::{CONNECTION_WINDOW, MAX_HEADERS, OpenError, STREAM_WINDOW, Tunnel, liveness},
    metrics::Held,
    names::{Door, HomeId, Name},
    node::Node,
    router::Holder,
    splice::{Meters, splice},
    time::Timestamp,
    tls::{self, MESH_ALPN, TlsError},
};

/// The largest body a mesh request or answer may carry.
const MAX_BODY: usize = 4096;
/// Look-ups at the peers in flight at once; past it, a home not already known reads as nowhere.
const MAX_LOOKUPS: usize = 64;
/// Streams a peer may have open on its connection here at once.
const MAX_PEER_STREAMS: u32 = 4096;
/// Connections to the mesh port being served at once, peers' and anyone else's.
const MAX_PEER_CONNECTIONS: usize = 256;
/// The first wait before trying a peer again.
const FIRST_BACKOFF: Duration = Duration::from_millis(250);
/// Announcements sent at once when catching a peer up.
const REANNOUNCE_AT_ONCE: usize = 32;

/// A link that authenticated, as one node announces it to another.
#[derive(Debug, Serialize, Deserialize)]
struct Announcement {
    home: String,
    link: String,
    node: String,
    epoch: i64,
}

struct Peer {
    name: String,
    address: String,
    sender: watch::Sender<Option<SendRequest<Bytes>>>,
}

/// The mesh: this node's peers, and the TLS both ways.
pub struct Mesh {
    peers: Vec<Peer>,
    client: Arc<ClientConfig>,
    server: Arc<ServerConfig>,
    lookups: Arc<Semaphore>,
    serving: Arc<Semaphore>,
}

impl std::fmt::Debug for Mesh {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.peers.iter().map(|peer| peer.name.as_str()).collect();
        f.debug_struct("Mesh").field("peers", &names).finish()
    }
}

impl Mesh {
    /// The mesh as `settings` describe it, for the node called `node`, whose certificate must be for that name.
    pub fn new(settings: &MeshSettings, node: &str) -> Result<Self, TlsError> {
        let chain = tls::load_chain(&settings.certificate.chain)?;
        if !tls::certificate_names(&chain[0], node) {
            return Err(TlsError::Name {
                path: settings.certificate.chain.clone(),
                name: node.to_owned(),
            });
        }
        let key = tls::load_key(&settings.certificate.key)?;
        let roots = tls::load_roots(&settings.ca)?;
        let server = tls::mesh_server(roots.clone(), chain.clone(), key.clone_key())?;
        let client = tls::mesh_client(roots, chain, key)?;
        Ok(Self {
            peers: settings
                .peers
                .iter()
                .map(|peer| Peer {
                    name: peer.name.clone(),
                    address: peer.address.clone(),
                    sender: watch::Sender::new(None),
                })
                .collect(),
            client: Arc::new(client),
            server: Arc::new(server),
            lookups: Arc::new(Semaphore::new(MAX_LOOKUPS)),
            serving: Arc::new(Semaphore::new(MAX_PEER_CONNECTIONS)),
        })
    }

    fn connected(&self) -> Vec<(String, SendRequest<Bytes>)> {
        self.peers
            .iter()
            .filter_map(|peer| {
                let sender = peer.sender.borrow().clone()?;
                Some((peer.name.clone(), sender))
            })
            .collect()
    }

    /// Tells every connected peer that `holder` holds `home`, in the background.
    pub fn announce(&self, node: &Arc<Node>, home: HomeId, holder: Holder) {
        for (peer, sender) in self.connected() {
            let node = node.clone();
            let holder = holder.clone();
            tokio::spawn(async move {
                if let Err(error) = announce_to(&node, sender, home, &holder).await {
                    debug!(peer, %error, "announcing a link failed");
                }
            });
        }
    }

    /// Asks every connected peer at once who holds `home`, and takes the newest answer. `None` when no peer could
    /// be asked: none is connected, or too many look-ups are in flight.
    pub async fn lookup(&self, node: &Node, home: &HomeId) -> Option<Option<Holder>> {
        let Ok(_permit) = self.lookups.clone().try_acquire_owned() else {
            return None;
        };
        let peers = self.connected();
        if peers.is_empty() {
            return None;
        }
        let path = format!("/v1/homes/{}", home.hex());
        let within = node.config.timings.lookup;
        let mut asked = JoinSet::new();
        for (peer, sender) in peers {
            let request = Request::builder()
                .method(Method::GET)
                .uri(path.as_str())
                .body(())
                .ok()?;
            asked.spawn(async move { (exchange(sender, request, None, within).await, peer) });
        }
        let mut newest: Option<Holder> = None;
        while let Some(answered) = asked.join_next().await {
            let Ok((Ok((StatusCode::OK, body)), peer)) = answered else {
                continue;
            };
            let Ok(holder) = serde_json::from_slice::<Holder>(&body) else {
                continue;
            };
            // A peer answers for its own links only.
            if holder.node != peer || !keys::is_id(&holder.link, "lnk_") {
                continue;
            }
            if newest
                .as_ref()
                .is_none_or(|known| holder.newer_than(known.epoch, &known.link))
            {
                newest = Some(holder);
            }
        }
        Some(newest)
    }

    /// Carries a client's connection for `home`'s `door` to `peer`, which holds `home`'s link.
    pub async fn forward(
        &self,
        node: &Node,
        peer: &str,
        home: &HomeId,
        door: Door,
        client: IpAddr,
    ) -> Result<Tunnel, OpenError> {
        let sender = self
            .peers
            .iter()
            .find(|known| known.name == peer)
            .and_then(|known| known.sender.borrow().clone())
            .ok_or(OpenError::Closed)?;
        let authority = format!("{}:443", node.names.home(home, door, &node.config.region));
        let request = Request::builder()
            .method(Method::CONNECT)
            .uri(authority)
            .header("althar-client", client.to_canonical().to_string())
            .body(())
            .map_err(|_| OpenError::Closed)?;
        let (response, send) = tokio::time::timeout(node.config.timings.stream_open, async {
            let mut sender = sender.ready().await?;
            let (response, send) = sender.send_request(request, false)?;
            Ok::<_, OpenError>((response.await?, send))
        })
        .await
        .map_err(|_| OpenError::Timeout)??;
        if response.status() != StatusCode::OK {
            return Err(OpenError::Refused(response.status()));
        }
        Ok(Tunnel::new(
            H2Reader::new(response.into_body()),
            H2Writer::new(send),
            node.stop.child_token(),
            None,
        ))
    }
}

/// Sends `request`, and `body` if any, and reads the answer, all within `within`.
async fn exchange(
    sender: SendRequest<Bytes>,
    request: Request<()>,
    body: Option<Bytes>,
    within: Duration,
) -> Result<(StatusCode, Bytes), String> {
    tokio::time::timeout(within, async {
        let mut sender = sender.ready().await.map_err(|error| error.to_string())?;
        let (response, mut send) = sender
            .send_request(request, body.is_none())
            .map_err(|error| error.to_string())?;
        if let Some(body) = body {
            send.send_data(body, true)
                .map_err(|error| error.to_string())?;
        }
        let response = response.await.map_err(|error| error.to_string())?;
        let status = response.status();
        Ok((status, read_body(response.into_body()).await?))
    })
    .await
    .map_err(|_| "no answer in time".to_owned())?
}

/// A request's or answer's body, refused past [`MAX_BODY`].
async fn read_body(mut body: RecvStream) -> Result<Bytes, String> {
    let mut read = BytesMut::new();
    while let Some(chunk) = body.data().await {
        let chunk = chunk.map_err(|error| error.to_string())?;
        let _ = body.flow_control().release_capacity(chunk.len());
        if read.len() + chunk.len() > MAX_BODY {
            return Err("body too large".to_owned());
        }
        read.extend_from_slice(&chunk);
    }
    Ok(read.freeze())
}

async fn announce_to(
    node: &Node,
    sender: SendRequest<Bytes>,
    home: HomeId,
    holder: &Holder,
) -> Result<(), String> {
    let body = serde_json::to_vec(&Announcement {
        home: home.to_string(),
        link: holder.link.clone(),
        node: holder.node.clone(),
        epoch: holder.epoch,
    })
    .map_err(|error| error.to_string())?;
    let request = Request::builder()
        .method(Method::POST)
        .uri("/v1/links")
        .header("content-type", "application/json")
        .body(())
        .map_err(|error| error.to_string())?;
    let (status, _) = exchange(
        sender,
        request,
        Some(Bytes::from(body)),
        node.config.timings.peer_request,
    )
    .await?;
    if status.is_success() {
        Ok(())
    } else {
        Err(format!("answered {status}"))
    }
}

/// Keeps a connection to every configured peer, each in a task of its own.
pub fn connect_peers(node: &Arc<Node>) {
    let Some(mesh) = &node.mesh else {
        return;
    };
    for index in 0..mesh.peers.len() {
        tokio::spawn(keep_connected(node.clone(), index));
    }
}

async fn keep_connected(node: Arc<Node>, index: usize) {
    let Some(mesh) = &node.mesh else {
        return;
    };
    let peer = &mesh.peers[index];
    let mut backoff = FIRST_BACKOFF;
    let mut said = false;
    loop {
        let attempt =
            tokio::time::timeout(node.config.timings.peer_request, connect(mesh, peer)).await;
        match attempt {
            Ok(Ok((sender, connection, ping_pong))) => {
                peer.sender.send_replace(Some(sender));
                let _held = Held::on(&node.metrics.peers);
                info!(peer = %peer.name, "peer connected");
                said = false;
                backoff = FIRST_BACKOFF;
                tokio::spawn(reannounce(node.clone(), index));
                tokio::pin!(connection);
                tokio::select! {
                    result = &mut connection => {
                        if let Err(error) = result {
                            debug!(peer = %peer.name, %error, "peer connection ended");
                        }
                    }
                    () = liveness(ping_pong, node.config.timings.ping) => {
                        debug!(peer = %peer.name, "peer stopped answering PINGs");
                    }
                    () = node.stop.cancelled() => {
                        peer.sender.send_replace(None);
                        return;
                    }
                }
                peer.sender.send_replace(None);
                warn!(peer = %peer.name, "peer connection lost");
            }
            failed => {
                let error = match failed {
                    Ok(Err(error)) => error,
                    _ => "no answer in time".to_owned(),
                };
                if said {
                    debug!(peer = %peer.name, %error, "couldn't reach peer");
                } else {
                    warn!(peer = %peer.name, %error, "couldn't reach peer");
                    said = true;
                }
            }
        }
        let jittered = backoff / 2
            + Duration::from_millis(keys::random_below(backoff.as_millis() as u64 / 2 + 1));
        tokio::select! {
            () = tokio::time::sleep(jittered) => {}
            () = node.stop.cancelled() => return,
        }
        backoff = (backoff * 2).min(node.config.timings.peer_backoff);
    }
}

type PeerConnection = h2::client::Connection<tokio_rustls::client::TlsStream<TcpStream>, Bytes>;

async fn connect(
    mesh: &Mesh,
    peer: &Peer,
) -> Result<(SendRequest<Bytes>, PeerConnection, PingPong), String> {
    let mut socket = None;
    let mut last = String::from("no address");
    for address in tokio::net::lookup_host(peer.address.as_str())
        .await
        .map_err(|error| error.to_string())?
    {
        match TcpStream::connect(address).await {
            Ok(connected) => {
                socket = Some(connected);
                break;
            }
            Err(error) => last = error.to_string(),
        }
    }
    let socket = socket.ok_or(last)?;
    let _ = socket.set_nodelay(true);
    let name = ServerName::try_from(peer.name.clone()).map_err(|error| error.to_string())?;
    let tls = TlsConnector::from(mesh.client.clone())
        .connect(name, socket)
        .await
        .map_err(|error| error.to_string())?;
    if tls.get_ref().1.alpn_protocol() != Some(MESH_ALPN) {
        return Err("the peer didn't agree to HTTP/2".to_owned());
    }
    let (sender, mut connection) = h2::client::Builder::new()
        .initial_window_size(STREAM_WINDOW)
        .initial_connection_window_size(CONNECTION_WINDOW)
        .max_header_list_size(MAX_HEADERS)
        .enable_push(false)
        .handshake::<_, Bytes>(tls)
        .await
        .map_err(|error| error.to_string())?;
    let ping_pong = connection
        .ping_pong()
        .ok_or_else(|| "no PING handle".to_owned())?;
    Ok((sender, connection, ping_pong))
}

/// Announces every link held here to one peer, which may have missed some while the connection was down.
async fn reannounce(node: Arc<Node>, index: usize) {
    let Some(mesh) = &node.mesh else {
        return;
    };
    let Some(sender) = mesh.peers[index].sender.borrow().clone() else {
        return;
    };
    let mut sending = JoinSet::new();
    for link in node.router.links() {
        if link.is_closed() {
            continue;
        }
        if sending.len() >= REANNOUNCE_AT_ONCE {
            sending.join_next().await;
        }
        let node = node.clone();
        let sender = sender.clone();
        sending.spawn(async move {
            let holder = link.holder(&node.config.node);
            let _ = announce_to(&node, sender, link.home, &holder).await;
        });
    }
    while sending.join_next().await.is_some() {}
}

/// Serves peers' connections to the mesh port until the node drains.
pub async fn listen(node: Arc<Node>, listener: TcpListener) {
    let Some(mesh) = &node.mesh else {
        return;
    };
    let draining = node.lifecycle.reached(Phase::Draining);
    tokio::pin!(draining);
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((socket, address)) => {
                    let Ok(permit) = mesh.serving.clone().try_acquire_owned() else {
                        debug!(%address, "too many mesh connections; closed");
                        continue;
                    };
                    // A peer makes one handshake at a time; one address can't hold the port's every place.
                    let Some(admitted) = node.limits.peer_handshakes.enter(client_key(address.ip())) else {
                        debug!(%address, "too many mesh handshakes from one address; closed");
                        continue;
                    };
                    let node = node.clone();
                    tokio::spawn(async move {
                        let _permit = permit;
                        serve_peer(node, socket, admitted).await;
                    });
                }
                Err(error) => {
                    warn!(%error, "accepting a mesh connection failed");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            },
            () = &mut draining => return,
            () = node.stop.cancelled() => return,
        }
    }
}

async fn serve_peer(node: Arc<Node>, socket: TcpStream, admitted: Admitted<IpAddr>) {
    let Some(mesh) = &node.mesh else {
        return;
    };
    let address = socket.peer_addr().map(|address| address.ip()).ok();
    let within = node.config.timings.peer_request;
    let accepted = tokio::time::timeout(
        within,
        TlsAcceptor::from(mesh.server.clone()).accept(socket),
    )
    .await;
    let Ok(Ok(tls)) = accepted else {
        debug!(?address, "a mesh connection's TLS failed");
        return;
    };
    let connection = tls.get_ref().1;
    let certificate = connection
        .peer_certificates()
        .and_then(|certificates| certificates.first());
    let Some(peer) = certificate.and_then(|certificate| {
        mesh.peers
            .iter()
            .find(|peer| tls::certificate_names(certificate, &peer.name))
            .map(|peer| peer.name.clone())
    }) else {
        warn!(
            ?address,
            "a mesh certificate for no configured peer; closed"
        );
        return;
    };
    if connection.alpn_protocol() != Some(MESH_ALPN) {
        return;
    }
    let handshake = h2::server::Builder::new()
        .initial_window_size(STREAM_WINDOW)
        .initial_connection_window_size(CONNECTION_WINDOW)
        .max_header_list_size(MAX_HEADERS)
        .max_concurrent_streams(MAX_PEER_STREAMS)
        .handshake::<_, Bytes>(tls);
    let Ok(Ok(mut connection)) = tokio::time::timeout(within, handshake).await else {
        debug!(peer, "a peer's HTTP/2 didn't start");
        return;
    };
    let Some(ping_pong) = connection.ping_pong() else {
        return;
    };
    drop(admitted);
    let alive = liveness(ping_pong, node.config.timings.ping);
    tokio::pin!(alive);
    // What the peer announces on this connection stands as long as the connection does.
    let claims = node.router.next_connection();
    debug!(peer, "peer connection accepted");
    loop {
        tokio::select! {
            request = connection.accept() => match request {
                Some(Ok((request, respond))) => {
                    tokio::spawn(answer(node.clone(), peer.clone(), claims, request, respond));
                }
                Some(Err(error)) => {
                    debug!(peer, %error, "peer connection failed");
                    break;
                }
                None => break,
            },
            () = &mut alive => {
                debug!(peer, "peer stopped answering PINGs");
                break;
            }
            () = node.stop.cancelled() => break,
        }
    }
    // What it announced here may no longer hold; ask again when it matters. What it announced on another of its
    // connections, one that replaced this, stands.
    node.router.forget_connection(claims);
}

fn reply(mut respond: SendResponse<Bytes>, status: StatusCode, body: Option<Vec<u8>>) {
    let response = Response::builder()
        .status(status)
        .body(())
        .unwrap_or_default();
    // If the peer reset the stream already, there's no one to answer.
    if let Ok(mut send) = respond.send_response(response, body.is_none())
        && let Some(body) = body
    {
        let _ = send.send_data(Bytes::from(body), true);
    }
}

async fn answer(
    node: Arc<Node>,
    peer: String,
    claims: u64,
    request: Request<RecvStream>,
    respond: SendResponse<Bytes>,
) {
    let method = request.method().clone();
    if method == Method::CONNECT {
        node.metrics.peer_requests.get("connect").inc();
        return carry(node, peer, request, respond).await;
    }
    let path = request.uri().path().to_owned();
    if method == Method::POST && path == "/v1/links" {
        node.metrics.peer_requests.get("announce").inc();
        let status = announced(&node, &peer, claims, request.into_body()).await;
        return reply(respond, status, None);
    }
    if method == Method::GET
        && let Some(hex) = path.strip_prefix("/v1/homes/")
    {
        node.metrics.peer_requests.get("lookup").inc();
        let holder = HomeId::from_hex(hex)
            .filter(|_| node.lifecycle.phase() < Phase::Draining)
            .and_then(|home| node.router.local(&home))
            .filter(|link| !link.is_closed())
            .map(|link| link.holder(&node.config.node));
        return match holder.and_then(|holder| serde_json::to_vec(&holder).ok()) {
            Some(body) => reply(respond, StatusCode::OK, Some(body)),
            None => reply(respond, StatusCode::NOT_FOUND, None),
        };
    }
    node.metrics.peer_requests.get("other").inc();
    reply(respond, StatusCode::NOT_FOUND, None);
}

/// A peer's announcement on its connection `claims`: recorded, and this node's older link for the home displaced.
async fn announced(node: &Node, peer: &str, claims: u64, body: RecvStream) -> StatusCode {
    let Ok(Ok(body)) =
        tokio::time::timeout(node.config.timings.peer_request, read_body(body)).await
    else {
        return StatusCode::BAD_REQUEST;
    };
    let Ok(announcement) = serde_json::from_slice::<Announcement>(&body) else {
        return StatusCode::BAD_REQUEST;
    };
    let Some(home) = HomeId::from_id(&announcement.home) else {
        return StatusCode::BAD_REQUEST;
    };
    if !keys::is_id(&announcement.link, "lnk_") || announcement.epoch < 0 {
        return StatusCode::BAD_REQUEST;
    }
    if announcement.node != peer {
        warn!(peer, named = %announcement.node, "a peer announced a link for another node; refused");
        return StatusCode::FORBIDDEN;
    }
    let holder = Holder {
        node: announcement.node,
        link: announcement.link,
        epoch: announcement.epoch,
    };
    if let Some(older) = node.router.announced(home, holder.clone(), claims) {
        warn!(
            %home,
            link = %older.id,
            address = %older.address,
            newer_node = %holder.node,
            newer = %holder.link,
            security = true,
            "a newer link for this home on a peer displaced the one here: two homes may hold one relay key",
        );
        if node.lifecycle.phase() < Phase::Draining {
            older.displace(Timestamp::from_millis(holder.epoch));
        }
    }
    StatusCode::NO_CONTENT
}

/// A client's connection a peer carries here: opened on this node's own link, never forwarded again.
async fn carry(
    node: Arc<Node>,
    peer: String,
    request: Request<RecvStream>,
    respond: SendResponse<Bytes>,
) {
    let asked = request
        .uri()
        .authority()
        .and_then(|authority| authority.as_str().strip_suffix(":443"))
        .and_then(|host| node.names.parse(host.as_bytes()))
        .and_then(|name| match name {
            Name::Home { home, door, region } if region == node.config.region => Some((home, door)),
            _ => None,
        });
    let client = request
        .headers()
        .get("althar-client")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<IpAddr>().ok());
    let (Some((home, door)), Some(client)) = (asked, client) else {
        return reply(respond, StatusCode::BAD_REQUEST, None);
    };
    if node.lifecycle.phase() >= Phase::Draining {
        return reply(respond, StatusCode::SERVICE_UNAVAILABLE, None);
    }
    let Some(link) = node.router.local(&home) else {
        return reply(respond, StatusCode::NOT_FOUND, None);
    };
    // The home is told the door the client asked for, by its name as this node writes it (§3.5).
    let authority = format!("{}:443", node.names.home(&home, door, &node.config.region));
    let opened = link
        .open(client, &peer, &authority, node.config.timings.stream_open)
        .await;
    let tunnel = match opened {
        Ok(tunnel) => tunnel,
        Err(OpenError::Refused(StatusCode::TOO_MANY_REQUESTS)) => {
            return reply(respond, StatusCode::TOO_MANY_REQUESTS, None);
        }
        Err(error) => {
            debug!(peer, %home, %error, "couldn't open a forwarded client's stream");
            return reply(respond, StatusCode::SERVICE_UNAVAILABLE, None);
        }
    };
    let mut respond = respond;
    let Ok(send) = respond.send_response(Response::new(()), false) else {
        return;
    };
    let _held = Held::on(&node.metrics.streams);
    let limits = crate::splice::Limits {
        bytes_per_second: node.config.limits.stream_bytes_per_second,
        idle: node.config.limits.stream_idle,
    };
    let spliced = splice(
        H2Reader::new(request.into_body()),
        H2Writer::new(send),
        tunnel.reader,
        tunnel.writer,
        &[],
        limits,
        Meters {
            to_home: node.metrics.bytes.get("to_home"),
            to_client: node.metrics.bytes.get("to_client"),
        },
        &tunnel.closed,
    )
    .await;
    debug!(
        peer,
        %home,
        ?door,
        to_home = spliced.to_home,
        to_client = spliced.to_client,
        ending = ?spliced.ending,
        "forwarded client stream closed",
    );
}
