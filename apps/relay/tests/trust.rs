//! Trust as a node lives it: bundles fetched over HTTPS and kept on disk across a restart, an older one refused, a
//! revocation closing a live link, a bundle taken while a link starts checked against it, and a lapsed bundle
//! stopping new links while the ones up stay.

mod common;

use std::{
    convert::Infallible,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use althar_relay::time::Clock;
use bytes::Bytes;
use common::*;
use http::{Response, StatusCode};
use http_body_util::Full;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use serde_json::json;
use tokio::{net::TcpListener, sync::Notify};
use tokio_rustls::TlsAcceptor;

/// An HTTPS server for `localhost` that serves whatever `served` holds (503 while it's empty), and the URL and CA
/// a node fetches it with.
async fn trust_server(world: &World, served: Arc<Mutex<Vec<u8>>>) -> (String, PathBuf) {
    let (chain, key) = world.public.issue(&["localhost"]);
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(chain.as_bytes())
        .filter_map(Result::ok)
        .collect();
    let Ok(key) = PrivateKeyDer::from_pem_slice(key.as_bytes()) else {
        panic!("a key");
    };
    let Ok(builder) =
        ServerConfig::builder_with_provider(provider()).with_safe_default_protocol_versions()
    else {
        panic!("TLS versions");
    };
    let Ok(config) = builder.with_no_client_auth().with_single_cert(chain, key) else {
        panic!("a server certificate");
    };
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let Ok(listener) = TcpListener::bind("127.0.0.1:0").await else {
        panic!("a port");
    };
    let Ok(address) = listener.local_addr() else {
        panic!("an address");
    };
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            let served = served.clone();
            tokio::spawn(async move {
                let Ok(tls) = acceptor.accept(socket).await else {
                    return;
                };
                let service = service_fn(move |_request| {
                    let body = served
                        .lock()
                        .map(|served| served.clone())
                        .unwrap_or_default();
                    async move {
                        let status = if body.is_empty() {
                            StatusCode::SERVICE_UNAVAILABLE
                        } else {
                            StatusCode::OK
                        };
                        let response = Response::builder()
                            .status(status)
                            .body(Full::new(Bytes::from(body)));
                        Ok::<_, Infallible>(response.unwrap_or_default())
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(tls), service)
                    .await;
            });
        }
    });
    let ca = world.write("public-ca.pem", &world.public.pem);
    (
        format!("https://localhost:{}/v1/relay/trust", address.port()),
        ca,
    )
}

fn serve(served: &Arc<Mutex<Vec<u8>>>, bundle: Vec<u8>) {
    if let Ok(mut held) = served.lock() {
        *held = bundle;
    }
}

fn fetching(url: &(String, PathBuf)) -> NodeOptions {
    let mut options = NodeOptions::named("eu-1");
    options.trust_url = Some(url.clone());
    options
}

#[tokio::test]
async fn a_fetched_bundle_is_kept_across_a_restart_and_an_older_one_is_refused() {
    let world = World::new();
    let served = Arc::new(Mutex::new(signed_bundle(|_| {})));
    let url = trust_server(&world, served.clone()).await;
    let mut first = world.start(fetching(&url), bind(false).await, None);
    assert!(
        eventually(Duration::from_secs(10), || async {
            first.metric("althar_relay_trust_seq").await == Some(7.0)
        })
        .await
    );
    let stored = std::fs::read(world.path("eu-1-trust.json")).unwrap_or_default();
    assert_eq!(stored, signed_bundle(|_| {}));
    let home = linked(&world, &first, HomeOptions::default()).await;
    drop(home);
    first.stop().await;

    // An older bundle, validly signed: a replay the node must not fall back to.
    serve(&served, signed_bundle(|bundle| bundle["seq"] = json!(5)));
    let second = world.start(fetching(&url), bind(false).await, None);
    assert_eq!(second.metric("althar_relay_trust_seq").await, Some(7.0));
    assert!(
        eventually(Duration::from_secs(10), || async {
            second
                .metric("althar_relay_trust_fetches_total{result=\"stale\"}")
                .await
                >= Some(2.0)
        })
        .await
    );
    assert_eq!(second.metric("althar_relay_trust_seq").await, Some(7.0));
    assert_eq!(
        std::fs::read(world.path("eu-1-trust.json")).unwrap_or_default(),
        stored
    );
    let _home = linked(&world, &second, HomeOptions::default()).await;
    // What isn't a bundle at all changes nothing either.
    serve(&served, b"{\"bundle\": \"not one\"}".to_vec());
    assert!(
        eventually(Duration::from_secs(10), || async {
            second
                .metric("althar_relay_trust_fetches_total{result=\"rejected\"}")
                .await
                >= Some(1.0)
        })
        .await
    );
    assert_eq!(second.metric("althar_relay_trust_seq").await, Some(7.0));
}

#[tokio::test]
async fn a_fetch_that_fails_comes_early_or_cant_be_stored_is_counted_and_tried_again() {
    let world = World::new();
    let served = Arc::new(Mutex::new(Vec::new()));
    let url = trust_server(&world, served.clone()).await;
    let mut options = fetching(&url);
    options.trust_every = Duration::from_millis(20);
    // Where the bundle is to be stored is a folder: nothing can be stored there.
    let _ = std::fs::create_dir(world.path("eu-1-trust.json"));
    let node = world.start(options, bind(false).await, None);
    let fetches = |result: &str| format!("althar_relay_trust_fetches_total{{result=\"{result}\"}}");
    let more_than = |result: &str, count: f64| {
        let line = fetches(result);
        let node = &node;
        async move {
            eventually(Duration::from_secs(5), || async {
                node.metric(&line).await > Some(count)
            })
            .await
        }
    };
    // Nothing served yet: the trust URL answers 503, and is asked again.
    assert!(more_than("failed", 1.0).await);
    // A bundle issued ahead of the node's clock is taken once it is in force, not before.
    serve(
        &served,
        signed_bundle(|bundle| bundle["issuedAt"] = json!("2026-12-01T10:00:00.000Z")),
    );
    assert!(more_than("early", 0.0).await);
    // One that can't be stored isn't used.
    let failed = node.metric(&fetches("failed")).await.unwrap_or_default();
    serve(&served, signed_bundle(|_| {}));
    assert!(more_than("failed", failed).await);
    assert_eq!(node.metric("althar_relay_trust_seq").await, Some(-1.0));
}

#[tokio::test]
async fn a_new_bundle_that_revokes_a_linked_home_closes_its_link() {
    let world = World::new();
    let served = Arc::new(Mutex::new(signed_bundle(|_| {})));
    let url = trust_server(&world, served.clone()).await;
    let node = world.start(fetching(&url), bind(false).await, None);
    assert!(
        eventually(Duration::from_secs(10), || async {
            node.metric("althar_relay_trust_seq").await == Some(7.0)
        })
        .await
    );
    let mut home = linked(&world, &node, HomeOptions::default()).await;
    serve(
        &served,
        signed_bundle(|bundle| {
            bundle["seq"] = json!(8);
            bundle["revoked"]["homes"] = json!([home_id().to_string()]);
        }),
    );
    let told = home.next_control(Duration::from_secs(10)).await;
    assert_eq!(told, Some(json!({"type": "refused", "reason": "revoked"})));
    assert!(home.ends_within(Duration::from_secs(5)).await);
    assert_eq!(node.metric("althar_relay_trust_seq").await, Some(8.0));
    assert_eq!(
        node.metric("althar_relay_link_closes_total{reason=\"revoked\"}")
            .await,
        Some(1.0)
    );
    let again = link(&world, node.public, HomeOptions::default()).await;
    assert_eq!(again.map(Linked::refusal).ok().as_deref(), Some("revoked"));
}

#[tokio::test]
async fn a_bundle_that_drops_a_links_signing_key_closes_it() {
    let world = World::new();
    let served = Arc::new(Mutex::new(signed_bundle(|_| {})));
    let url = trust_server(&world, served.clone()).await;
    let node = world.start(fetching(&url), bind(false).await, None);
    assert!(
        eventually(Duration::from_secs(10), || async {
            node.metric("althar_relay_trust_seq").await == Some(7.0)
        })
        .await
    );
    let mut home = linked(&world, &node, HomeOptions::default()).await;
    serve(
        &served,
        signed_bundle(|bundle| {
            bundle["seq"] = json!(8);
            bundle["keys"] = json!([]);
        }),
    );
    let told = home.next_control(Duration::from_secs(10)).await;
    assert_eq!(told, Some(json!({"type": "refused", "reason": "pass"})));
    assert!(home.ends_within(Duration::from_secs(5)).await);
}

#[tokio::test]
async fn a_lapsed_bundle_refuses_new_links_and_keeps_those_up() {
    let world = World::new();
    let now = world.clock.now();
    let lapsing =
        signed_bundle(|bundle| bundle["expiresAt"] = json!(now.add_millis(3_600_000).to_string()));
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, Some(lapsing));
    let pass = pass_lasting(now, Duration::from_secs(24 * 3600));
    let _home = linked(&world, &node, HomeOptions::with_pass(pass.clone())).await;
    world.clock.advance(2 * 3_600_000);
    let refused = link(&world, node.public, HomeOptions::with_pass(pass)).await;
    assert_eq!(refused.map(Linked::refusal).ok().as_deref(), Some("trust"));
    assert!(reaches_home(&world, node.public, "eu").await);
}

#[tokio::test]
async fn a_bundle_taken_while_a_link_starts_is_checked_against_that_link() {
    let world = World::new();
    let node = world.start(
        NodeOptions::named("eu-1"),
        bind(false).await,
        Some(signed_bundle(|_| {})),
    );
    // Welcomed under seq 7; its control stream opens only once seq 8 is held.
    let answer = Arc::new(Notify::new());
    let options = HomeOptions {
        answer_after: Some(answer.clone()),
        ..HomeOptions::default()
    };
    let mut home = match link(&world, node.public, options).await {
        Ok(linked) => linked.home(),
        Err(error) => panic!("the home links: {error}"),
    };
    // Seq 8 keeps the pass's signing key, but only for passes issued before this one was.
    let narrowed = signed_bundle(|bundle| {
        bundle["seq"] = json!(8);
        bundle["keys"][0]["until"] = json!("2026-11-30T14:00:00.000Z");
    });
    let offered = node.node.trust.offer(narrowed, world.clock.now()).await;
    assert!(offered.is_ok(), "{offered:?}");
    answer.notify_one();
    let told = home.next_control(Duration::from_secs(5)).await;
    assert_eq!(told, Some(json!({"type": "refused", "reason": "pass"})));
    assert!(home.ends_within(Duration::from_secs(5)).await);
    assert_eq!(
        node.metric("althar_relay_link_closes_total{reason=\"pass\"}")
            .await,
        Some(1.0)
    );
}
