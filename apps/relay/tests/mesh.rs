//! Two nodes of a region: a client reaching a home linked to the other node, found by announcement or by asking, by
//! the name it asked for, a newer link on one node displacing the older on the other whichever comes up first, and
//! the mesh port refusing what isn't a peer.

mod common;

use std::{sync::Arc, time::Duration};

use althar_relay::{
    router::Known,
    time::{Clock, Timestamp},
};
use bytes::Bytes;
use common::*;
use http::{Method, Request, StatusCode};
use rustls::{
    ClientConfig,
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, pem::PemObject},
};
use tokio::{io::AsyncReadExt, net::TcpStream, time::Instant};
use tokio_rustls::TlsConnector;

fn bundle() -> Option<Vec<u8>> {
    Some(signed_bundle(|_| {}))
}

/// What a peer posts to announce a link for `home` that authenticated on `node` at `epoch`.
fn announcement(home: &str, node: &str, epoch: i64) -> String {
    serde_json::json!({
        "home": home,
        "link": format!("lnk_{}", "ab".repeat(16)),
        "node": node,
        "epoch": epoch,
    })
    .to_string()
}

/// Nodes eu-1 and eu-2, each the other's peer, connected.
async fn two_nodes(world: &World) -> (TestNode, TestNode) {
    let (first, second) = (bind(true).await, bind(true).await);
    let address = |listeners: &althar_relay::node::Listeners| {
        listeners
            .mesh
            .as_ref()
            .and_then(|mesh| mesh.local_addr().ok())
            .unwrap_or_else(|| panic!("a mesh port"))
    };
    let mut one = NodeOptions::named("eu-1");
    one.mesh = true;
    one.peers = vec![("eu-2".into(), address(&second))];
    let mut two = NodeOptions::named("eu-2");
    two.mesh = true;
    two.peers = vec![("eu-1".into(), address(&first))];
    let a = world.start(one, first, bundle());
    let b = world.start(two, second, bundle());
    let connected = eventually(Duration::from_secs(10), || async {
        a.metric("althar_relay_peers").await == Some(1.0)
            && b.metric("althar_relay_peers").await == Some(1.0)
    })
    .await;
    assert!(connected, "the nodes reach each other");
    (a, b)
}

#[tokio::test]
async fn a_client_reaches_a_home_linked_to_the_other_node() {
    let world = World::new();
    let (a, b) = two_nodes(&world).await;
    let mut home = linked(&world, &b, HomeOptions::default()).await;
    // eu-1 hears of the link from eu-2's announcement.
    assert!(
        eventually(Duration::from_secs(5), || async {
            a.metric("althar_relay_table_entries{table=\"announcements\"}")
                .await
                == Some(1.0)
        })
        .await
    );
    let stream = client(&world, a.public, &home_name("eu"), &[b"h2"], None).await;
    let Ok(mut stream) = stream else {
        panic!(
            "the client reaches the home through eu-1: {:?}",
            stream.err()
        );
    };
    assert!(echo_round(&mut stream, b"across the mesh").await);
    assert!(echo_round(&mut stream, &vec![9u8; 300_000]).await);
    let opened = tokio::time::timeout(Duration::from_secs(5), home.clients.recv())
        .await
        .ok()
        .flatten();
    let Some(opened) = opened else {
        panic!("the home saw the stream");
    };
    // The name the client asked for, the node it reached, and the client as that node saw it.
    assert_eq!(opened.authority, format!("{}:443", home_name("eu")));
    assert_eq!(opened.header("althar-relay-node"), Some("eu-1"));
    assert_eq!(opened.header("althar-client"), Some("127.0.0.1"));
    assert!(
        eventually(Duration::from_secs(5), || async {
            b.metric("althar_relay_peer_requests_total{kind=\"connect\"}")
                .await
                == Some(1.0)
                && b.metric("althar_relay_peer_requests_total{kind=\"announce\"}")
                    .await
                    .is_some()
        })
        .await
    );
    assert_eq!(
        a.metric("althar_relay_peer_lookups_total{result=\"found\"}")
            .await,
        Some(0.0)
    );
}

#[tokio::test]
async fn a_worker_forwarded_to_the_other_node_reaches_its_home_by_the_name_it_asked_for() {
    let world = World::new();
    let (a, b) = two_nodes(&world).await;
    let mut home = linked(&world, &b, HomeOptions::default()).await;
    assert!(reaches(&world, a.public, &workers_name("eu")).await);
    let opened = tokio::time::timeout(Duration::from_secs(5), home.clients.recv())
        .await
        .ok()
        .flatten();
    let Some(opened) = opened else {
        panic!("the home saw the stream");
    };
    // Carried across the mesh, the stream keeps the door the worker asked for.
    assert_eq!(opened.authority, format!("{}:443", workers_name("eu")));
    assert_eq!(opened.header("althar-relay-node"), Some("eu-1"));
    assert_eq!(opened.header("althar-client"), Some("127.0.0.1"));
    assert_eq!(
        b.metric("althar_relay_peer_requests_total{kind=\"connect\"}")
            .await,
        Some(1.0)
    );
}

#[tokio::test]
async fn a_peer_that_comes_back_hears_again_of_the_links_it_missed() {
    let world = World::new();
    let (mut a, b) = two_nodes(&world).await;
    let (Some(away), Some(peer)) = (a.mesh, b.mesh) else {
        panic!("mesh ports");
    };
    a.stop().await;
    assert!(
        eventually(Duration::from_secs(5), || async {
            b.metric("althar_relay_peers").await == Some(0.0)
        })
        .await
    );
    // While eu-1 is away, a home links to eu-2, which can't tell eu-1.
    let _home = linked(&world, &b, HomeOptions::default()).await;
    // eu-1 comes back where it was, knowing nothing.
    let mut listeners = bind(false).await;
    listeners.mesh = Some(
        tokio::net::TcpListener::bind(away)
            .await
            .unwrap_or_else(|error| panic!("{away}: {error}")),
    );
    let mut options = NodeOptions::named("eu-1");
    options.mesh = true;
    options.peers = vec![("eu-2".into(), peer)];
    let back = world.start(options, listeners, bundle());
    // eu-2 connects again and announces what it holds, so eu-1 knows where the home is without asking.
    assert!(
        eventually(Duration::from_secs(10), || async {
            back.metric("althar_relay_table_entries{table=\"announcements\"}")
                .await
                == Some(1.0)
        })
        .await
    );
    assert!(reaches_home(&world, back.public, "eu").await);
    assert_eq!(
        back.metric("althar_relay_peer_lookups_total{result=\"found\"}")
            .await,
        Some(0.0)
    );
}

#[tokio::test]
async fn a_node_that_missed_the_announcement_asks_its_peers_and_keeps_the_answer() {
    let world = World::new();
    let (a, b) = two_nodes(&world).await;
    let _home = linked(&world, &b, HomeOptions::default()).await;
    assert!(
        eventually(Duration::from_secs(5), || async {
            a.metric("althar_relay_table_entries{table=\"announcements\"}")
                .await
                == Some(1.0)
        })
        .await
    );
    a.node.router.forget(&home_id(), "eu-2");
    assert!(reaches_home(&world, a.public, "eu").await);
    assert_eq!(
        a.metric("althar_relay_peer_lookups_total{result=\"found\"}")
            .await,
        Some(1.0)
    );
    // The answer is kept: a second client needs no look-up.
    assert!(reaches_home(&world, a.public, "eu").await);
    assert_eq!(
        a.metric("althar_relay_peer_lookups_total{result=\"found\"}")
            .await,
        Some(1.0)
    );
    // A home no node holds: asked once, then answered from what was kept.
    let nowhere = format!("h-{}.eu.{DOMAIN}", "ee".repeat(16));
    for _ in 0..2 {
        let error = client(&world, a.public, &nowhere, &[b"h2"], None)
            .await
            .err();
        assert_eq!(
            error.as_ref().and_then(alert_of),
            Some(rustls::AlertDescription::UnrecognisedName)
        );
    }
    assert_eq!(
        a.metric("althar_relay_peer_lookups_total{result=\"not_found\"}")
            .await,
        Some(1.0)
    );
}

#[tokio::test]
async fn a_stale_announcement_is_forgotten_and_answered_as_an_absent_home() {
    let world = World::new();
    let (a, b) = two_nodes(&world).await;
    let home = linked(&world, &b, HomeOptions::default()).await;
    assert!(
        eventually(Duration::from_secs(5), || async {
            a.metric("althar_relay_table_entries{table=\"announcements\"}")
                .await
                == Some(1.0)
        })
        .await
    );
    // The home goes; nothing tells eu-1, which still thinks eu-2 holds it.
    drop(home);
    assert!(
        eventually(Duration::from_secs(5), || async {
            b.node.router.count() == 0
        })
        .await
    );
    let error = client(&world, a.public, &home_name("eu"), &[b"h2"], None)
        .await
        .err();
    assert_eq!(
        error.as_ref().and_then(alert_of),
        Some(rustls::AlertDescription::UnrecognisedName)
    );
    assert_eq!(
        a.metric("althar_relay_table_entries{table=\"announcements\"}")
            .await,
        Some(0.0)
    );
    assert_eq!(
        a.metric("althar_relay_streams_opened_total{result=\"refused\"}")
            .await,
        Some(1.0)
    );
}

#[tokio::test]
async fn a_newer_link_on_one_node_displaces_the_older_on_the_other() {
    let world = World::new();
    let (a, b) = two_nodes(&world).await;
    let mut older = linked(&world, &a, HomeOptions::default()).await;
    let mut newer = linked(&world, &b, HomeOptions::default()).await;
    let newer_id = newer.welcome["link"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let told = older.next_control(Duration::from_secs(5)).await;
    assert_eq!(
        told.as_ref().map(|frame| frame["type"].clone()),
        Some(serde_json::json!("displaced"))
    );
    assert!(older.ends_within(Duration::from_secs(5)).await);
    // A client reaching eu-1 now goes to the newer link, on eu-2.
    assert!(
        eventually(Duration::from_secs(5), || async {
            a.node.router.local(&home_id()).is_none()
        })
        .await
    );
    assert!(reaches_home(&world, a.public, "eu").await);
    assert!(
        tokio::time::timeout(Duration::from_secs(5), newer.clients.recv())
            .await
            .ok()
            .flatten()
            .is_some()
    );
    assert_eq!(
        a.metric("althar_relay_link_closes_total{reason=\"displaced\"}")
            .await,
        Some(1.0)
    );
    // eu-2's link keeps the home and is told nothing, though eu-1 announced its older one.
    assert!(
        b.node
            .router
            .local(&home_id())
            .is_some_and(|link| link.id == newer_id)
    );
    assert_eq!(newer.next_control(Duration::from_millis(300)).await, None);
}

#[tokio::test]
async fn a_link_older_than_a_peers_claim_is_told_displaced_and_never_routed_to() {
    let world = World::new();
    let (a, _b) = two_nodes(&world).await;
    let Some(mesh) = a.mesh else {
        panic!("a mesh port");
    };
    let peer = mesh_client(&world, mesh, Some(world.mesh.issue(&["eu-2"]))).await;
    let Ok(peer) = peer else {
        panic!("a peer connects: {:?}", peer.err());
    };
    // eu-2 holds a link for the home that authenticated later than any link to eu-1 now can.
    let later = world.clock.now().millis() + 3_600_000;
    assert_eq!(
        post_link(
            peer.clone(),
            announcement(&home_id().to_string(), "eu-2", later)
        )
        .await,
        Ok(StatusCode::NO_CONTENT)
    );
    let mut home = match link(&world, a.public, HomeOptions::default()).await {
        Ok(linked) => linked.home(),
        Err(error) => panic!("the home links: {error}"),
    };
    let told = home.next_control(Duration::from_secs(5)).await;
    assert_eq!(
        told,
        Some(serde_json::json!({
            "type": "displaced",
            "at": Timestamp::from_millis(later).to_string(),
        }))
    );
    assert!(home.ends_within(Duration::from_secs(5)).await);
    assert!(a.node.router.local(&home_id()).is_none());
    assert_eq!(a.node.router.held_and_reserved(), 0);
    assert!(matches!(
        a.node.router.find(&home_id(), Instant::now()),
        Known::At(holder) if holder.node == "eu-2"
    ));
    assert!(
        eventually(Duration::from_secs(5), || async {
            a.metric("althar_relay_link_closes_total{reason=\"displaced\"}")
                .await
                == Some(1.0)
                && a.metric("althar_relay_links").await == Some(0.0)
        })
        .await
    );
    drop(peer);
}

#[tokio::test]
async fn one_address_holds_only_a_few_mesh_handshakes_at_once() {
    let world = World::new();
    let (a, _b) = two_nodes(&world).await;
    let Some(mesh) = a.mesh else {
        panic!("a mesh port");
    };
    let mut held = Vec::new();
    for _ in 0..4 {
        match TcpStream::connect(mesh).await {
            Ok(socket) => held.push(socket),
            Err(error) => panic!("{error}"),
        }
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    // A fifth from the same address, saying nothing either, is closed at once; the four wait out their handshake.
    let Ok(mut fifth) = TcpStream::connect(mesh).await else {
        panic!("a fifth connection");
    };
    let mut byte = [0u8; 1];
    let read = tokio::time::timeout(Duration::from_secs(1), fifth.read(&mut byte)).await;
    assert!(matches!(read, Ok(Ok(0)) | Ok(Err(_))), "{read:?}");
    let first = tokio::time::timeout(Duration::from_millis(300), held[0].read(&mut byte)).await;
    assert!(first.is_err(), "{first:?}");
}

/// An HTTP/2 connection to a node's mesh port presenting `certificate` (none at all for `None`).
async fn mesh_client(
    world: &World,
    address: std::net::SocketAddr,
    certificate: Option<(String, String)>,
) -> Result<h2::client::SendRequest<Bytes>, String> {
    let builder = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|error| error.to_string())?
        .with_root_certificates(world.mesh.roots());
    let mut config = match certificate {
        Some((chain, key)) => {
            let chain: Vec<CertificateDer<'static>> =
                CertificateDer::pem_slice_iter(chain.as_bytes())
                    .filter_map(Result::ok)
                    .collect();
            let key =
                PrivateKeyDer::from_pem_slice(key.as_bytes()).map_err(|error| error.to_string())?;
            builder
                .with_client_auth_cert(chain, key)
                .map_err(|error| error.to_string())?
        }
        None => builder.with_no_client_auth(),
    };
    config.alpn_protocols = vec![b"h2".to_vec()];
    let socket = TcpStream::connect(address)
        .await
        .map_err(|error| error.to_string())?;
    let name = ServerName::try_from("eu-1").map_err(|error| error.to_string())?;
    let tls = TlsConnector::from(Arc::new(config))
        .connect(name, socket)
        .await
        .map_err(|error| error.to_string())?;
    let (sender, connection) = h2::client::handshake(tls)
        .await
        .map_err(|error| error.to_string())?;
    tokio::spawn(connection);
    Ok(sender)
}

async fn post_link(
    sender: h2::client::SendRequest<Bytes>,
    body: String,
) -> Result<StatusCode, String> {
    let request = Request::builder()
        .method(Method::POST)
        .uri("https://eu-1/v1/links")
        .body(())
        .map_err(|error| error.to_string())?;
    let mut sender = sender.ready().await.map_err(|error| error.to_string())?;
    let (response, mut send) = sender
        .send_request(request, false)
        .map_err(|error| error.to_string())?;
    send.send_data(Bytes::from(body), true)
        .map_err(|error| error.to_string())?;
    let response = tokio::time::timeout(Duration::from_secs(5), response)
        .await
        .map_err(|_| "no answer".to_owned())?
        .map_err(|error| error.to_string())?;
    Ok(response.status())
}

async fn look_up(sender: h2::client::SendRequest<Bytes>) -> Result<StatusCode, String> {
    let request = Request::builder()
        .method(Method::GET)
        .uri(format!("https://eu-1/v1/homes/{}", home_id().hex()))
        .body(())
        .map_err(|error| error.to_string())?;
    let mut sender = sender.ready().await.map_err(|error| error.to_string())?;
    let (response, _) = sender
        .send_request(request, true)
        .map_err(|error| error.to_string())?;
    let response = tokio::time::timeout(Duration::from_secs(5), response)
        .await
        .map_err(|_| "no answer".to_owned())?
        .map_err(|error| error.to_string())?;
    Ok(response.status())
}

#[tokio::test]
async fn the_mesh_port_answers_only_configured_peers() {
    let world = World::new();
    let (a, _b) = two_nodes(&world).await;
    let Some(mesh) = a.mesh else {
        panic!("a mesh port");
    };
    // A configured peer is answered: eu-1 holds no link for the home.
    let peer = mesh_client(&world, mesh, Some(world.mesh.issue(&["eu-2"]))).await;
    let Ok(peer) = peer else {
        panic!("a peer connects: {:?}", peer.err());
    };
    assert_eq!(look_up(peer.clone()).await, Ok(StatusCode::NOT_FOUND));
    // A peer announces only its own links.
    let announce = |node: &str| announcement(&home_id().to_string(), node, 1);
    assert_eq!(
        post_link(peer.clone(), announce("eu-3")).await,
        Ok(StatusCode::FORBIDDEN)
    );
    assert_eq!(
        post_link(peer.clone(), "{\"home\": 1}".into()).await,
        Ok(StatusCode::BAD_REQUEST)
    );
    assert_eq!(
        post_link(peer.clone(), announce("eu-2")).await,
        Ok(StatusCode::NO_CONTENT)
    );
    assert_eq!(
        a.metric("althar_relay_table_entries{table=\"announcements\"}")
            .await,
        Some(1.0)
    );
    // What a peer announced lasts as long as the connection it announced on. A peer whose connection is replaced
    // announces again on the new one, and that outlasts the old.
    let other_home = format!("home_{}", "cd".repeat(16));
    assert_eq!(
        post_link(peer.clone(), announcement(&other_home, "eu-2", 1)).await,
        Ok(StatusCode::NO_CONTENT)
    );
    let again = mesh_client(&world, mesh, Some(world.mesh.issue(&["eu-2"]))).await;
    let Ok(again) = again else {
        panic!("the peer connects again: {:?}", again.err());
    };
    assert_eq!(
        post_link(again.clone(), announce("eu-2")).await,
        Ok(StatusCode::NO_CONTENT)
    );
    drop(peer);
    assert!(
        eventually(Duration::from_secs(5), || async {
            a.metric("althar_relay_table_entries{table=\"announcements\"}")
                .await
                == Some(1.0)
        })
        .await
    );
    assert!(matches!(
        a.node.router.find(&home_id(), Instant::now()),
        Known::At(holder) if holder.node == "eu-2"
    ));
    drop(again);
    assert!(
        eventually(Duration::from_secs(5), || async {
            a.metric("althar_relay_table_entries{table=\"announcements\"}")
                .await
                == Some(0.0)
        })
        .await
    );
    // A certificate from the region's authority for a node that isn't a peer is not.
    let stranger = mesh_client(&world, mesh, Some(world.mesh.issue(&["eu-9"]))).await;
    let status = match stranger {
        Ok(sender) => look_up(sender).await,
        Err(error) => Err(error),
    };
    assert!(status.is_err(), "{status:?}");
    // Nor is a connection with no certificate, or one from another authority.
    // (In TLS 1.3 a client hears its certificate was refused only after it thinks the handshake is done.)
    let anonymous = mesh_client(&world, mesh, None).await;
    let status = match anonymous {
        Ok(sender) => look_up(sender).await,
        Err(error) => Err(error),
    };
    assert!(status.is_err(), "{status:?}");
    let other = Authority::new("Another CA");
    let foreign = mesh_client(&world, mesh, Some(other.issue(&["eu-2"]))).await;
    let status = match foreign {
        Ok(sender) => look_up(sender).await,
        Err(error) => Err(error),
    };
    assert!(status.is_err(), "{status:?}");
}
