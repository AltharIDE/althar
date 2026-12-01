//! A node going away (PROTOCOL.md §3.9): readiness fails at once, connections are still taken for the grace period,
//! then links are told `draining` and the listener closes; what's in flight carries on, each link closing once its
//! streams have, until nothing is left or the timeout cuts it.

mod common;

use std::{sync::Arc, time::Duration};

use althar_relay::{config::DrainSettings, drain::Phase};
use common::*;
use serde_json::json;
use tokio::{io::AsyncReadExt, net::TcpStream, sync::Notify, time::Instant};

fn bundle() -> Option<Vec<u8>> {
    Some(signed_bundle(|_| {}))
}

fn draining(grace: Duration, timeout: Duration) -> NodeOptions {
    let mut options = NodeOptions::named("eu-1");
    options.drain = Some(DrainSettings { grace, timeout });
    options
}

#[tokio::test]
async fn a_draining_node_fails_readiness_tells_its_links_and_stops_once_nothing_is_left() {
    let world = World::new();
    let mut node = world.start(
        draining(Duration::from_millis(1500), Duration::from_secs(10)),
        bind(false).await,
        bundle(),
    );
    let mut home = linked(&world, &node, HomeOptions::default()).await;
    let stream = client(&world, node.public, &home_name("eu"), &[b"h2"], None).await;
    let Ok(mut stream) = stream else {
        panic!("a client reaches the home");
    };
    assert!(echo_round(&mut stream, b"before").await);
    let Some(running) = node.running.take() else {
        panic!("a running node");
    };
    running.drain();
    assert!(
        eventually(Duration::from_millis(500), || async {
            admin_get(node.admin, "/readyz").await.0 == 503
        })
        .await
    );
    assert_eq!(admin_get(node.admin, "/healthz").await.0, 200);
    // Within the grace period the node still takes clients: DNS and balancers are still moving on.
    assert!(reaches_home(&world, node.public, "eu").await);
    // But not new links, which it would only tell to go: the home links elsewhere now.
    let another = link(&world, node.public, HomeOptions::default()).await;
    assert_eq!(another.map(Linked::refusal).ok().as_deref(), Some("busy"));
    // Then the link is told, and the listener closes.
    let told = home.next_control(Duration::from_secs(5)).await;
    assert_eq!(told, Some(json!({"type": "draining"})));
    assert!(
        eventually(Duration::from_secs(2), || async {
            TcpStream::connect(node.public).await.is_err()
        })
        .await
    );
    assert_eq!(node.metric("althar_relay_draining").await, Some(1.0));
    // What's in flight carries on.
    assert!(echo_round(&mut stream, b"during").await);
    // The client finishes: the link has no streams left, so the node closes it, and with nothing left it stops
    // well before its timeout.
    drop(stream);
    assert!(home.ends_within(Duration::from_secs(5)).await);
    // Read from the node itself: its admin port goes once it stops.
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.node.metrics.link_closes.get("drained").get() == 1
        })
        .await
    );
    let started = Instant::now();
    let stopped = tokio::time::timeout(Duration::from_secs(5), running.stopped()).await;
    assert!(stopped.is_ok(), "the node stops once nothing is left");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_link_that_comes_up_while_the_node_drains_is_told_at_once() {
    let world = World::new();
    let mut node = world.start(
        draining(Duration::from_millis(100), Duration::from_secs(10)),
        bind(false).await,
        bundle(),
    );
    // Welcomed while the node serves; its control stream opens only once the node has told its links to go.
    let answer = Arc::new(Notify::new());
    let options = HomeOptions {
        answer_after: Some(answer.clone()),
        ..HomeOptions::default()
    };
    let mut home = match link(&world, node.public, options).await {
        Ok(linked) => linked.home(),
        Err(error) => panic!("the home links: {error}"),
    };
    let Some(running) = node.running.take() else {
        panic!("a running node");
    };
    running.drain();
    let reached = tokio::time::timeout(
        Duration::from_secs(5),
        node.node.lifecycle.reached(Phase::Draining),
    )
    .await;
    assert!(reached.is_ok());
    // It holds no link yet, and nothing is flowing, but it waits for the one still starting.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(node.node.lifecycle.phase(), Phase::Draining);
    answer.notify_one();
    assert_eq!(
        home.next_control(Duration::from_secs(5)).await,
        Some(json!({"type": "draining"}))
    );
    // It has no streams: it closes once its home has had a moment to hear, and the node stops.
    assert!(home.ends_within(Duration::from_secs(5)).await);
    // Read from the node itself: its admin port goes once it stops.
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.node.metrics.link_closes.get("drained").get() == 1
        })
        .await
    );
    let stopped = tokio::time::timeout(Duration::from_secs(5), running.stopped()).await;
    assert!(stopped.is_ok(), "the node stops once nothing is left");
}

#[tokio::test]
async fn the_drain_timeout_closes_what_is_left() {
    let world = World::new();
    let mut node = world.start(
        draining(Duration::from_millis(100), Duration::from_millis(600)),
        bind(false).await,
        bundle(),
    );
    let home = linked(&world, &node, HomeOptions::default()).await;
    let stream = client(&world, node.public, &home_name("eu"), &[b"h2"], None).await;
    let Ok(mut stream) = stream else {
        panic!("a client reaches the home");
    };
    assert!(echo_round(&mut stream, b"still here").await);
    let Some(running) = node.running.take() else {
        panic!("a running node");
    };
    let started = Instant::now();
    running.drain();
    let stopped = tokio::time::timeout(Duration::from_secs(5), running.stopped()).await;
    assert!(stopped.is_ok(), "the node stops at its timeout");
    assert!(
        started.elapsed() >= Duration::from_millis(650),
        "{:?}",
        started.elapsed()
    );
    // The client's stream and the link were cut.
    let mut rest = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut rest)).await;
    assert!(matches!(read, Ok(Err(_)) | Ok(Ok(_))), "{read:?}");
    assert!(home.ends_within(Duration::from_secs(5)).await);
}
