//! A client reaching its home through one node, by the home's name for its API or for its workers: the bytes both
//! ways, what the home is told about the client, and the answers a client gets when the node won't carry it.

mod common;

use std::{net::SocketAddr, time::Duration};

use common::*;
use rustls::AlertDescription;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn bundle() -> Option<Vec<u8>> {
    Some(signed_bundle(|_| {}))
}

#[tokio::test]
async fn a_client_reaches_its_home_end_to_end_with_the_homes_own_tls() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let mut home = linked(&world, &node, HomeOptions::default()).await;
    assert_eq!(home.welcome["type"], "welcome");
    assert_eq!(home.welcome["protocol"], 1);
    assert_eq!(home.welcome["node"], "eu-1");
    assert_eq!(home.welcome["pingSeconds"], 1);
    assert!(
        home.welcome["link"]
            .as_str()
            .is_some_and(|id| id.starts_with("lnk_") && id.len() == 36)
    );

    let stream = client(
        &world,
        node.public,
        &home_name("eu"),
        &[b"h2", b"http/1.1"],
        None,
    )
    .await;
    let mut stream = match stream {
        Ok(stream) => stream,
        Err(error) => panic!("the client reaches the home: {error}"),
    };
    // The client's TLS ran to the home: the certificate it pinned is the home's own, and ALPN is the home's.
    assert_eq!(stream.get_ref().1.alpn_protocol(), Some(&b"h2"[..]));
    assert!(echo_round(&mut stream, b"hello, home").await);
    assert!(echo_round(&mut stream, &vec![42u8; 100_000]).await);

    let Some(opened) = tokio::time::timeout(Duration::from_secs(5), home.clients.recv())
        .await
        .ok()
        .flatten()
    else {
        panic!("the home saw the stream");
    };
    assert_eq!(opened.authority, format!("{}:443", home_name("eu")));
    assert_eq!(opened.header("althar-client"), Some("127.0.0.1"));
    assert_eq!(opened.header("althar-relay-node"), Some("eu-1"));

    // The client half-closes; the home's echo ends, and the stream closes cleanly.
    assert!(stream.shutdown().await.is_ok());
    let mut rest = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut rest)).await;
    assert!(matches!(read, Ok(Ok(0))), "{read:?}");

    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_streams_opened_total{result=\"spliced\"}")
                .await
                == Some(1.0)
                && node.metric("althar_relay_streams").await == Some(0.0)
        })
        .await
    );
    assert_eq!(node.metric("althar_relay_links").await, Some(1.0));
}

#[tokio::test]
async fn a_worker_reaches_its_home_by_the_homes_name_for_its_workers() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let mut home = linked(&world, &node, HomeOptions::default()).await;
    // A name in any case is the same name; the home is told it as the relay writes it, in lower case.
    for name in [workers_name("eu"), workers_name("eu").to_ascii_uppercase()] {
        let stream = client(&world, node.public, &name, &[b"h2"], None).await;
        let Ok(mut stream) = stream else {
            panic!("{name} reaches the home: {:?}", stream.err());
        };
        assert!(echo_round(&mut stream, b"hello, home, from a worker").await);
        let Some(opened) = tokio::time::timeout(Duration::from_secs(5), home.clients.recv())
            .await
            .ok()
            .flatten()
        else {
            panic!("the home saw the stream");
        };
        // The same link as the home's API, told the door the worker asked for.
        assert_eq!(opened.authority, format!("{}:443", workers_name("eu")));
        assert_eq!(opened.header("althar-client"), Some("127.0.0.1"));
        assert_eq!(opened.header("althar-relay-node"), Some("eu-1"));
    }
    assert!(reaches_home(&world, node.public, "eu").await);
    let opened = tokio::time::timeout(Duration::from_secs(5), home.clients.recv())
        .await
        .ok()
        .flatten();
    assert_eq!(
        opened.map(|opened| opened.authority),
        Some(format!("{}:443", home_name("eu")))
    );
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_streams_opened_total{result=\"spliced\"}")
                .await
                == Some(3.0)
        })
        .await
    );
}

#[tokio::test]
async fn an_unknown_or_unlinked_home_reads_as_an_unrecognized_name() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let other = format!("h-{}.eu.{DOMAIN}", "ab".repeat(16));
    for name in [
        home_name("eu"),
        workers_name("eu"),
        other,
        format!("w-{}.eu.{DOMAIN}", "ab".repeat(16)),
        format!("h-{}.na.{DOMAIN}", home_id().hex()),
        workers_name("na"),
        "example.com".into(),
    ] {
        let error = client(&world, node.public, &name, &[b"h2"], None)
            .await
            .err();
        let alert = error.as_ref().and_then(alert_of);
        assert_eq!(
            alert,
            Some(AlertDescription::UnrecognisedName),
            "{name}: {error:?}"
        );
    }
    // The link's name in another region is not this node's either.
    let options = HomeOptions {
        server_name: "link.na.althar-relay.net".into(),
        ..HomeOptions::default()
    };
    let error = link(&world, node.public, options).await.err();
    assert_eq!(
        error.as_ref().and_then(alert_of),
        Some(AlertDescription::UnrecognisedName),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_protocol_other_than_the_homes_https_is_refused() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let _home = linked(&world, &node, HomeOptions::default()).await;
    for name in [home_name("eu"), workers_name("eu")] {
        for alpn in [
            &[&b"acme-tls/1"[..]][..],
            &[b"h2", b"acme-tls/1"],
            &[b"althar-link/1"],
        ] {
            let error = client(&world, node.public, &name, alpn, None).await.err();
            assert_eq!(
                error.as_ref().and_then(alert_of),
                Some(AlertDescription::NoApplicationProtocol),
                "{name} {alpn:?}: {error:?}"
            );
        }
    }
    // No ALPN at all is the home's business.
    let stream = client(&world, node.public, &home_name("eu"), &[], None).await;
    assert!(stream.is_ok(), "{:?}", stream.err());
}

#[tokio::test]
async fn a_home_that_refuses_a_client_closes_the_clients_connection() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let options = HomeOptions {
        status: http::StatusCode::TOO_MANY_REQUESTS,
        ..HomeOptions::default()
    };
    let _home = linked(&world, &node, options).await;
    let result = client(&world, node.public, &home_name("eu"), &[b"h2"], None).await;
    assert!(result.is_err());
    assert_eq!(result.err().as_ref().and_then(alert_of), None);
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_streams_opened_total{result=\"refused\"}")
                .await
                == Some(1.0)
        })
        .await
    );
}

#[tokio::test]
async fn with_proxy_protocol_required_the_header_names_the_client_and_nothing_else_gets_in() {
    let world = World::new();
    let mut options = NodeOptions::named("eu-1");
    options.proxy = true;
    let node = world.start(options, bind(false).await, bundle());
    let balancer: SocketAddr = "203.0.113.200:443"
        .parse()
        .unwrap_or_else(|error| panic!("{error}"));
    let home_side: SocketAddr = "198.51.100.7:40000"
        .parse()
        .unwrap_or_else(|error| panic!("{error}"));
    let home_options = HomeOptions {
        proxy_header: Some(proxy_header(home_side, balancer)),
        ..HomeOptions::default()
    };
    let mut home = linked(&world, &node, home_options).await;
    let client_address: SocketAddr = "203.0.113.9:51234"
        .parse()
        .unwrap_or_else(|error| panic!("{error}"));
    let header = proxy_header(client_address, balancer);
    let stream = client(
        &world,
        node.public,
        &home_name("eu"),
        &[b"h2"],
        Some(header),
    )
    .await;
    let Ok(mut stream) = stream else {
        panic!(
            "a client behind the balancer reaches the home: {:?}",
            stream.err()
        );
    };
    assert!(echo_round(&mut stream, b"through the balancer").await);
    let opened = tokio::time::timeout(Duration::from_secs(5), home.clients.recv())
        .await
        .ok()
        .flatten();
    assert_eq!(
        opened
            .as_ref()
            .and_then(|opened| opened.header("althar-client")),
        Some("203.0.113.9")
    );
    // Without the header, the connection is closed without a word.
    let error = client(&world, node.public, &home_name("eu"), &[b"h2"], None)
        .await
        .err();
    assert!(error.is_some());
    assert_eq!(error.as_ref().and_then(alert_of), None);
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_connections_total{outcome=\"proxy\"}")
                .await
                == Some(1.0)
        })
        .await
    );
}

#[tokio::test]
async fn proxy_headers_are_taken_only_from_the_balancers_addresses() {
    let world = World::new();
    let mut options = NodeOptions::named("eu-1");
    options.proxy = true;
    options.top = "proxy_protocol_from = [\"10.0.0.0/8\"]".into();
    let node = world.start(options, bind(false).await, bundle());
    let claimed: SocketAddr = "203.0.113.9:51234"
        .parse()
        .unwrap_or_else(|error| panic!("{error}"));
    let balancer: SocketAddr = "10.0.0.1:443"
        .parse()
        .unwrap_or_else(|error| panic!("{error}"));
    // This connection comes from 127.0.0.1, which isn't the balancer: its header names no one.
    let error = client(
        &world,
        node.public,
        &home_name("eu"),
        &[b"h2"],
        Some(proxy_header(claimed, balancer)),
    )
    .await
    .err();
    assert!(error.is_some());
    assert_eq!(error.as_ref().and_then(alert_of), None);
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_connections_total{outcome=\"proxy\"}")
                .await
                == Some(1.0)
        })
        .await
    );
}

#[tokio::test]
async fn the_admin_port_answers_health_readiness_and_metrics() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    assert_eq!(
        admin_get(node.admin, "/healthz").await,
        (200, "ok\n".into())
    );
    assert_eq!(
        admin_get(node.admin, "/readyz").await,
        (200, "ready\n".into())
    );
    let (status, metrics) = admin_get(node.admin, "/metrics").await;
    assert_eq!(status, 200);
    assert!(metrics.contains("althar_relay_trust_seq 7"), "{metrics}");
    assert!(metrics.contains("althar_relay_ready 1"));
    assert!(metrics.contains("althar_relay_table_entries{table=\"client\"} 0"));
    assert_eq!(admin_get(node.admin, "/nothing").await.0, 404);
}

#[tokio::test]
async fn a_proxy_header_that_names_no_client_is_closed() {
    let world = World::new();
    let mut options = NodeOptions::named("eu-1");
    options.proxy = true;
    let node = world.start(options, bind(false).await, bundle());
    let balancer: SocketAddr = "203.0.113.200:443"
        .parse()
        .unwrap_or_else(|error| panic!("{error}"));
    let home_side: SocketAddr = "198.51.100.7:40000"
        .parse()
        .unwrap_or_else(|error| panic!("{error}"));
    let _home = linked(
        &world,
        &node,
        HomeOptions {
            proxy_header: Some(proxy_header(home_side, balancer)),
            ..HomeOptions::default()
        },
    )
    .await;
    // LOCAL is the balancer's own connection, a health check: there is no client to limit or to name to the home.
    let local = b"\r\n\r\n\0\r\nQUIT\n\x20\x00\x00\x00".to_vec();
    let error = client(&world, node.public, &home_name("eu"), &[b"h2"], Some(local))
        .await
        .err();
    assert!(error.is_some());
    assert_eq!(error.as_ref().and_then(alert_of), None);
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_connections_total{outcome=\"local\"}")
                .await
                == Some(1.0)
        })
        .await
    );
}
