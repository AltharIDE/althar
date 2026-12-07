//! The limits (PROTOCOL.md §8) as a client meets them: new connections per home and per client, unrecognized names
//! answered then met with silence, streams per home, the time a ClientHello may take, and connections one address
//! may hold before its ClientHello.

mod common;

use std::{net::SocketAddr, time::Duration};

use common::*;
use rustls::AlertDescription;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

fn bundle() -> Option<Vec<u8>> {
    Some(signed_bundle(|_| {}))
}

fn limited(limits: &str) -> NodeOptions {
    let mut options = NodeOptions::named("eu-1");
    options.limits = limits.to_owned();
    options
}

/// Whether a connection for `name` was closed without a word: no alert, no home.
async fn closed_silently(world: &World, node: &TestNode, name: &str) -> bool {
    match client(world, node.public, name, &[b"h2"], None).await {
        Ok(_) => false,
        Err(error) => alert_of(&error).is_none(),
    }
}

#[tokio::test]
async fn new_connections_per_home_and_client_are_limited() {
    let world = World::new();
    let node = world.start(
        limited("client_per_home = { per_minute = 1, burst = 2 }"),
        bind(false).await,
        bundle(),
    );
    let _home = linked(&world, &node, HomeOptions::default()).await;
    assert!(reaches_home(&world, node.public, "eu").await);
    assert!(reaches_home(&world, node.public, "eu").await);
    assert!(closed_silently(&world, &node, &home_name("eu")).await);
    // The home's name for its workers is the same home's, and counts with it.
    assert!(closed_silently(&world, &node, &workers_name("eu")).await);
    assert_eq!(
        node.metric("althar_relay_connections_total{outcome=\"limited\"}")
            .await,
        Some(2.0)
    );
    // The limit is the home's: other names aren't held to it.
    let error = client(
        &world,
        node.public,
        &format!("h-{}.eu.{DOMAIN}", "ab".repeat(16)),
        &[b"h2"],
        None,
    )
    .await;
    assert_eq!(
        error.err().as_ref().and_then(alert_of),
        Some(AlertDescription::UnrecognisedName)
    );
}

#[tokio::test]
async fn new_connections_per_client_are_limited_across_homes() {
    let world = World::new();
    let node = world.start(
        limited("client = { per_minute = 1, burst = 3 }"),
        bind(false).await,
        bundle(),
    );
    for index in 0..3u8 {
        let name = format!("h-{}.eu.{DOMAIN}", format!("{index:02x}").repeat(16));
        let error = client(&world, node.public, &name, &[b"h2"], None)
            .await
            .err();
        assert_eq!(
            error.as_ref().and_then(alert_of),
            Some(AlertDescription::UnrecognisedName),
            "{name}"
        );
    }
    assert!(closed_silently(&world, &node, &format!("h-{}.eu.{DOMAIN}", "ff".repeat(16))).await);
    assert_eq!(
        node.metric("althar_relay_connections_total{outcome=\"limited\"}")
            .await,
        Some(1.0)
    );
}

#[tokio::test]
async fn unrecognized_names_are_answered_then_met_with_silence() {
    let world = World::new();
    let node = world.start(
        limited("unrecognized = { per_minute = 1, burst = 2 }"),
        bind(false).await,
        bundle(),
    );
    for _ in 0..2 {
        let error = client(&world, node.public, "example.com", &[b"h2"], None)
            .await
            .err();
        assert_eq!(
            error.as_ref().and_then(alert_of),
            Some(AlertDescription::UnrecognisedName)
        );
    }
    assert!(closed_silently(&world, &node, "example.com").await);
    assert!(closed_silently(&world, &node, &format!("link.na.{DOMAIN}")).await);
    assert_eq!(
        node.metric("althar_relay_connections_total{outcome=\"silenced\"}")
            .await,
        Some(2.0)
    );
    assert_eq!(
        node.metric("althar_relay_table_entries{table=\"unrecognized\"}")
            .await,
        Some(1.0)
    );
}

#[tokio::test]
async fn a_home_holds_a_bounded_number_of_open_streams() {
    let world = World::new();
    let node = world.start(limited("streams_per_home = 1"), bind(false).await, bundle());
    let _home = linked(&world, &node, HomeOptions::default()).await;
    let first = client(&world, node.public, &home_name("eu"), &[b"h2"], None).await;
    let Ok(mut first) = first else {
        panic!("the first stream opens");
    };
    assert!(echo_round(&mut first, b"holding the only stream").await);
    assert!(closed_silently(&world, &node, &home_name("eu")).await);
    assert_eq!(
        node.metric("althar_relay_streams_opened_total{result=\"busy\"}")
            .await,
        Some(1.0)
    );
    drop(first);
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_streams").await == Some(0.0)
        })
        .await
    );
    assert!(reaches_home(&world, node.public, "eu").await);
}

#[tokio::test]
async fn a_connection_that_sends_no_client_hello_is_closed_in_time() {
    let world = World::new();
    let node = world.start(
        limited("client_hello_seconds = 1"),
        bind(false).await,
        bundle(),
    );
    let Ok(mut socket) = TcpStream::connect(node.public).await else {
        panic!("a connection");
    };
    let started = tokio::time::Instant::now();
    let mut buffer = [0u8; 16];
    let read = tokio::time::timeout(Duration::from_secs(5), socket.read(&mut buffer)).await;
    assert!(matches!(read, Ok(Ok(0)) | Ok(Err(_))), "{read:?}");
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(900) && took < Duration::from_secs(3),
        "{took:?}"
    );
    assert_eq!(
        node.metric("althar_relay_connections_total{outcome=\"timeout\"}")
            .await,
        Some(1.0)
    );
    // Bytes that aren't TLS are closed at once.
    let Ok(mut socket) = TcpStream::connect(node.public).await else {
        panic!("a connection");
    };
    let _ = tokio::io::AsyncWriteExt::write_all(&mut socket, b"GET / HTTP/1.1\r\n\r\n").await;
    let read = tokio::time::timeout(Duration::from_secs(1), socket.read(&mut buffer)).await;
    assert!(matches!(read, Ok(Ok(0)) | Ok(Err(_))), "{read:?}");
    assert_eq!(
        node.metric("althar_relay_connections_total{outcome=\"malformed\"}")
            .await,
        Some(1.0)
    );
}

#[tokio::test]
async fn one_address_holding_sockets_open_cannot_shut_anyone_else_out() {
    let world = World::new();
    let mut options = limited("max_connections = 20\nhandshakes_per_address = 4");
    options.proxy = true;
    let node = world.start(options, bind(false).await, bundle());
    let address =
        |text: &str| -> SocketAddr { text.parse().unwrap_or_else(|error| panic!("{error}")) };
    let balancer = address("203.0.113.200:443");
    let _home = linked(
        &world,
        &node,
        HomeOptions {
            proxy_header: Some(proxy_header(address("198.51.100.7:40000"), balancer)),
            ..HomeOptions::default()
        },
    )
    .await;
    // A stranger opens 19 connections and says nothing past the balancer's header: enough, unchecked, to fill the
    // node with the link.
    let stranger = address("203.0.113.9:50000");
    let mut idle = Vec::new();
    for _ in 0..19 {
        let Ok(mut socket) = TcpStream::connect(node.public).await else {
            panic!("a connection");
        };
        if socket
            .write_all(&proxy_header(stranger, balancer))
            .await
            .is_err()
        {
            panic!("the header goes out");
        }
        idle.push(socket);
    }
    // Four wait out their ClientHello's time; the rest are closed at once.
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_connections_total{outcome=\"crowded\"}")
                .await
                == Some(15.0)
        })
        .await
    );
    // A device of the home's, from its own address, still gets through.
    let device = proxy_header(address("198.51.100.20:50001"), balancer);
    let stream = client(
        &world,
        node.public,
        &home_name("eu"),
        &[b"h2"],
        Some(device),
    )
    .await;
    let Ok(mut stream) = stream else {
        panic!("the home's device gets through: {:?}", stream.err());
    };
    assert!(echo_round(&mut stream, b"still here").await);
    assert_eq!(
        node.metric("althar_relay_connections_total{outcome=\"full\"}")
            .await,
        Some(0.0)
    );
}
