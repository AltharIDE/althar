//! The public port (PROTOCOL.md §2): one listener for clients and links. Each connection gets five seconds to send
//! its PROXY header (where one is required) and its whole ClientHello; then its server name decides. The link's
//! name is terminated here; a home's name is passed through to wherever its link is; anything else is answered
//! `unrecognized_name`, as many times a minute as the limits allow, then with silence.
//!
//! Nothing a client sends is answered with anything that tells it more than "can't be reached": a home that isn't
//! linked and one that never existed look the same, and a client over its limits is just closed.

use std::{net::IpAddr, sync::Arc, time::Duration};

use tokio::{
    io::AsyncWriteExt,
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    time::Instant,
};
use tracing::{debug, info, warn};

use crate::{
    client_hello::{self, ClientHello},
    config::ProxyProtocol,
    drain::Phase,
    limits::client_key,
    link::{self, OpenError},
    metrics::Held,
    names::{Door, HomeId, Name},
    node::{Node, Route},
    proxy::{self, Header},
    splice::{Limits, Meters, splice},
    tls::{LINK_ALPN, NO_APPLICATION_PROTOCOL, UNRECOGNIZED_NAME, alert},
};

/// The ALPN protocols a client may offer for passthrough: the home's HTTPS, nothing else.
const PASSTHROUGH_ALPN: [&[u8]; 2] = [b"h2", b"http/1.1"];
/// The longest an alert may take to send before the connection is just closed.
const ALERT_TIME: Duration = Duration::from_secs(1);

/// Accepts connections until the node drains.
pub async fn listen(node: Arc<Node>, listener: TcpListener) {
    let open = Arc::new(Semaphore::new(node.config.limits.max_connections));
    let draining = node.lifecycle.reached(Phase::Draining);
    tokio::pin!(draining);
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((socket, peer)) => {
                    let Ok(permit) = open.clone().try_acquire_owned() else {
                        node.metrics.connections.get("full").inc();
                        continue;
                    };
                    let node = node.clone();
                    tokio::spawn(async move {
                        let _permit = permit;
                        handle(node, socket, peer.ip()).await;
                    });
                }
                Err(error) => {
                    // Out of file descriptors, most likely: wait a moment rather than spin.
                    warn!(%error, "accepting a connection failed");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            },
            () = &mut draining => return,
            () = node.stop.cancelled() => return,
        }
    }
}

async fn handle(node: Arc<Node>, mut socket: TcpStream, peer: IpAddr) {
    let started = Instant::now();
    let deadline = started + node.config.limits.client_hello;
    let _ = socket.set_nodelay(true);
    let client = match node.config.proxy_protocol {
        ProxyProtocol::Off => peer,
        ProxyProtocol::Required => {
            if !node
                .config
                .proxy_from
                .iter()
                .any(|range| range.contains(peer))
            {
                node.metrics.connections.get("proxy").inc();
                debug!(%peer, "a connection from outside proxy_protocol_from; closed");
                return;
            }
            match tokio::time::timeout_at(deadline, proxy::read(&mut socket)).await {
                Ok(Ok(Header::Proxied { source, .. })) => source.ip(),
                // The balancer's own connection, a health check: it has its answer, and is closed.
                Ok(Ok(Header::Local)) => {
                    node.metrics.connections.get("local").inc();
                    return;
                }
                Ok(Err(error)) => {
                    node.metrics.connections.get("proxy").inc();
                    debug!(%error, "no PROXY header; closed");
                    return;
                }
                Err(_) => {
                    node.metrics.connections.get("timeout").inc();
                    return;
                }
            }
        }
    }
    .to_canonical();
    // Counted against its client from here until its ClientHello (or, for a link, its hello) is read: one address
    // can hold only so many connections open by sending nothing. Others' connections are counted apart, so a stranger
    // fills only its own share.
    let Some(admitted) = node.limits.handshakes.enter(client_key(client)) else {
        node.metrics.connections.get("crowded").inc();
        return;
    };
    let (hello, raw) =
        match tokio::time::timeout_at(deadline, client_hello::read(&mut socket)).await {
            Ok(Ok(read)) => read,
            Ok(Err(error)) => {
                node.metrics.connections.get("malformed").inc();
                debug!(%error, "closed without a reply");
                return;
            }
            Err(_) => {
                node.metrics.connections.get("timeout").inc();
                return;
            }
        };
    match node.names.parse(&hello.server_name) {
        Some(Name::Link { region }) if region == node.config.region => {
            if !node
                .limits
                .link_attempts
                .allow(&client_key(client), Instant::now())
            {
                node.metrics.connections.get("limited").inc();
                return;
            }
            // A link speaks althar-link/1 or nothing (§3): known from the ClientHello, before any handshake.
            let offered = hello.alpn.as_ref();
            if !offered
                .is_some_and(|protocols| protocols.iter().any(|protocol| protocol == LINK_ALPN))
            {
                node.metrics
                    .connections
                    .get("no_application_protocol")
                    .inc();
                send_alert(&mut socket, NO_APPLICATION_PROTOCOL).await;
                return;
            }
            node.metrics.connections.get("link").inc();
            link::serve(node, socket, raw, client, admitted).await;
        }
        Some(Name::Home { home, door, region }) if region == node.config.region => {
            drop(admitted);
            passthrough(node, socket, client, home, door, &hello, raw, started).await;
        }
        _ => {
            drop(admitted);
            unrecognized(&node, socket, client).await;
        }
    }
}

/// Answers `unrecognized_name`, while the client's limit allows; past it, closes in silence.
async fn unrecognized(node: &Node, mut socket: TcpStream, client: IpAddr) {
    if !node
        .limits
        .unrecognized
        .allow(&client_key(client), Instant::now())
    {
        node.metrics.connections.get("silenced").inc();
        return;
    }
    node.metrics.connections.get("unrecognized").inc();
    send_alert(&mut socket, UNRECOGNIZED_NAME).await;
}

async fn send_alert(socket: &mut TcpStream, description: u8) {
    let _ = tokio::time::timeout(ALERT_TIME, async {
        socket.write_all(&alert(description)).await?;
        socket.shutdown().await
    })
    .await;
}

/// Joins a client to its home's link, here or on a peer (§4), by the name of the door it asked for.
#[allow(clippy::too_many_arguments)]
async fn passthrough(
    node: Arc<Node>,
    mut socket: TcpStream,
    client: IpAddr,
    home: HomeId,
    door: Door,
    hello: &ClientHello,
    raw: Vec<u8>,
    started: Instant,
) {
    if let Some(offered) = &hello.alpn
        && offered
            .iter()
            .any(|protocol| !PASSTHROUGH_ALPN.contains(&protocol.as_slice()))
    {
        node.metrics
            .connections
            .get("no_application_protocol")
            .inc();
        send_alert(&mut socket, NO_APPLICATION_PROTOCOL).await;
        return;
    }
    let key = client_key(client);
    if !node.limits.client.allow(&key, Instant::now()) {
        node.metrics.connections.get("limited").inc();
        return;
    }
    let route = node.route(&home).await;
    if matches!(route, Route::Nowhere) {
        return unrecognized(&node, socket, client).await;
    }
    if !node
        .limits
        .client_per_home
        .allow(&(home, key), Instant::now())
    {
        node.metrics.connections.get("limited").inc();
        return;
    }
    node.metrics.connections.get("home").inc();
    let authority = format!("{}:443", node.names.home(&home, door, &node.config.region));
    let opened = match &route {
        Route::Here(link) => {
            link.open(
                client,
                &node.config.node,
                &authority,
                node.config.timings.stream_open,
            )
            .await
        }
        Route::At(holder) => match &node.mesh {
            Some(mesh) => mesh.forward(&node, &holder.node, &home, door, client).await,
            None => Err(OpenError::Closed),
        },
        Route::Nowhere => Err(OpenError::Closed),
    };
    let tunnel = match opened {
        Ok(tunnel) => tunnel,
        Err(error) => {
            let result = match &error {
                OpenError::Busy => "busy",
                OpenError::Refused(_) => "refused",
                OpenError::Closed if matches!(route, Route::At(_)) => "unreachable",
                _ => "failed",
            };
            node.metrics.streams_opened.get(result).inc();
            debug!(%home, %error, client = %node.shown(client), "couldn't open the client's stream");
            if let (Route::At(holder), OpenError::Refused(http::StatusCode::NOT_FOUND)) =
                (&route, &error)
            {
                // The peer no longer holds the home, which nothing has told the client yet: forget the peer's
                // claim, so the next client asks again, and answer as for any home that isn't linked.
                node.router.forget(&home, &holder.node);
                return unrecognized(&node, socket, client).await;
            }
            return;
        }
    };
    node.metrics.streams_opened.get("spliced").inc();
    node.metrics.stream_open_seconds.observe(started.elapsed());
    let _held = Held::on(&node.metrics.streams);
    let (read, write) = socket.into_split();
    let limits = Limits {
        bytes_per_second: node.config.limits.stream_bytes_per_second,
        idle: node.config.limits.stream_idle,
    };
    let opened_at = Instant::now();
    let spliced = splice(
        read,
        write,
        tunnel.reader,
        tunnel.writer,
        &raw,
        limits,
        Meters {
            to_home: node.metrics.bytes.get("to_home"),
            to_client: node.metrics.bytes.get("to_client"),
        },
        &tunnel.closed,
    )
    .await;
    info!(
        %home,
        ?door,
        client = %node.shown(client),
        to_home = spliced.to_home,
        to_client = spliced.to_client,
        seconds = opened_at.elapsed().as_secs(),
        ending = ?spliced.ending,
        "client stream closed",
    );
}
