//! A home's link through its life: refused with the reason that applies, renewed past its first pass's end, closed
//! when its pass ends, displaced by a newer link whichever comes up first, and found dead when PINGs go unanswered.

mod common;

use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use althar_relay::time::Clock;
use common::*;
use rustls::AlertDescription;
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Notify,
};

fn bundle() -> Option<Vec<u8>> {
    Some(signed_bundle(|_| {}))
}

/// A home that is welcomed, then holds off answering until `answer` is told: its link is up only after that.
fn held_back(answer: &Arc<Notify>) -> HomeOptions {
    HomeOptions {
        answer_after: Some(answer.clone()),
        ..HomeOptions::default()
    }
}

async fn welcomed(world: &World, node: &TestNode, options: HomeOptions) -> Home {
    match link(world, node.public, options).await {
        Ok(linked) => linked.home(),
        Err(error) => panic!("the link answers: {error}"),
    }
}

fn link_id(home: &Home) -> String {
    home.welcome["link"].as_str().unwrap_or_default().to_owned()
}

async fn refused(world: &World, node: &TestNode, options: HomeOptions) -> String {
    match link(world, node.public, options).await {
        Ok(linked) => linked.refusal(),
        Err(error) => panic!("the link answers: {error}"),
    }
}

#[tokio::test]
async fn a_link_is_refused_with_the_reason_that_applies() {
    let world = World::new();
    let mut options = NodeOptions::named("eu-1");
    options.limits = "link_attempts = { per_minute = 60, burst = 60 }".into();
    let node = world.start(options, bind(false).await, bundle());
    let vectors = vectors();
    let now = world.clock.now();
    let cases = [
        (
            "protocol",
            HomeOptions {
                protocols: vec![2],
                ..HomeOptions::default()
            },
        ),
        (
            "pass",
            HomeOptions::with_pass(vectors["pass"]["tampered"].clone()),
        ),
        (
            "pass",
            HomeOptions::with_pass(vectors["pass"]["wrongDomain"].clone()),
        ),
        (
            "pass",
            HomeOptions::with_pass(json!({"pass": {}, "kid": "rk_x", "sig": "AA"})),
        ),
        (
            "pass",
            HomeOptions::with_pass(signed_pass(|pass| {
                pass["notBefore"] = json!(now.add_millis(60_000).to_string())
            })),
        ),
        (
            "expired",
            HomeOptions::with_pass(signed_pass(|pass| {
                pass["notAfter"] = json!(now.to_string())
            })),
        ),
        (
            "region",
            HomeOptions::with_pass(signed_pass(|pass| pass["regions"] = json!(["na"]))),
        ),
        (
            "proof",
            HomeOptions {
                proof: Proof::OtherSession,
                ..HomeOptions::default()
            },
        ),
        (
            "proof",
            HomeOptions {
                proof: Proof::OtherKey,
                ..HomeOptions::default()
            },
        ),
    ];
    for (reason, options) in cases {
        assert_eq!(refused(&world, &node, options).await, reason);
    }
    for reason in ["protocol", "pass", "expired", "region", "proof"] {
        let line = format!("althar_relay_link_handshakes_total{{result=\"{reason}\"}}");
        assert!(
            node.metric(&line).await.is_some_and(|count| count >= 1.0),
            "{line}"
        );
    }
    assert_eq!(node.metric("althar_relay_links").await, Some(0.0));

    // A home offering no ALPN, or another protocol, isn't spoken to at all.
    let none = link(
        &world,
        node.public,
        HomeOptions {
            alpn: vec![],
            ..HomeOptions::default()
        },
    )
    .await;
    let none = none.err();
    assert_eq!(
        none.as_ref().and_then(alert_of),
        Some(AlertDescription::NoApplicationProtocol),
        "{none:?}"
    );
    let other = link(
        &world,
        node.public,
        HomeOptions {
            alpn: vec![b"h2".to_vec()],
            ..HomeOptions::default()
        },
    )
    .await;
    let other = other.err();
    assert_eq!(
        other.as_ref().and_then(alert_of),
        Some(AlertDescription::NoApplicationProtocol),
        "{other:?}"
    );
}

#[tokio::test]
async fn a_revoked_home_or_pass_is_refused() {
    let world = World::new();
    let revoking = signed_bundle(|bundle| bundle["revoked"]["serials"] = json!(["1842003"]));
    let node = world.start(
        NodeOptions::named("eu-1"),
        bind(false).await,
        Some(revoking),
    );
    assert_eq!(
        refused(&world, &node, HomeOptions::default()).await,
        "revoked"
    );
    let world = World::new();
    let revoking =
        signed_bundle(|bundle| bundle["revoked"]["homes"] = json!([home_id().to_string()]));
    let node = world.start(
        NodeOptions::named("eu-1"),
        bind(false).await,
        Some(revoking),
    );
    assert_eq!(
        refused(&world, &node, HomeOptions::default()).await,
        "revoked"
    );
}

#[tokio::test]
async fn a_node_without_a_current_trust_bundle_refuses_links() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, None);
    assert_eq!(
        refused(&world, &node, HomeOptions::default()).await,
        "trust"
    );
    assert_eq!(node.metric("althar_relay_trust_seq").await, Some(-1.0));
}

#[tokio::test]
async fn a_full_node_refuses_links_as_busy() {
    let world = World::new();
    let mut options = NodeOptions::named("eu-1");
    options.limits = "max_links = 1".into();
    let node = world.start(options, bind(false).await, bundle());
    // A link holds its place from its welcome, before it is up: two hellos at once can't both take the last one.
    let answer = Arc::new(Notify::new());
    let first = welcomed(&world, &node, held_back(&answer)).await;
    let other = signed_pass(|pass| pass["home"] = json!(format!("home_{}", "cd".repeat(16))));
    assert_eq!(
        refused(&world, &node, HomeOptions::with_pass(other.clone())).await,
        "busy"
    );
    answer.notify_one();
    let first_id = link_id(&first);
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.node
                .router
                .local(&home_id())
                .is_some_and(|link| link.id == first_id)
        })
        .await
    );
    assert_eq!(
        refused(&world, &node, HomeOptions::with_pass(other)).await,
        "busy"
    );
    // The home itself linking again takes no more room: its new link replaces the old.
    let _again = linked(&world, &node, HomeOptions::default()).await;
    assert_eq!(node.node.router.count(), 1);
}

#[tokio::test]
async fn a_renewed_pass_keeps_the_link_past_the_first_ones_end() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let now = world.clock.now();
    let first = pass_lasting(now, Duration::from_secs(3600));
    let first_end = first["pass"]["notAfter"].clone();
    let mut home = linked(&world, &node, HomeOptions::with_pass(first)).await;
    // The pass ends within six hours: the home is told at once.
    let expiring = home.next_control(Duration::from_secs(5)).await;
    assert_eq!(
        expiring,
        Some(json!({"type": "expiring", "notAfter": first_end}))
    );
    let renewed = pass_lasting(now, Duration::from_secs(3 * 3600));
    let renewed_end = renewed["pass"]["notAfter"].clone();
    home.send(json!({"type": "pass", "pass": renewed}));
    // Still within six hours of the renewed pass's end, so the home hears of that one too.
    let expiring = home.next_control(Duration::from_secs(5)).await;
    assert_eq!(
        expiring,
        Some(json!({"type": "expiring", "notAfter": renewed_end}))
    );
    // An hour and a minute on, the first pass would have ended; the link holds.
    world.clock.advance(3_660_000);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!home.ended.is_cancelled());
    assert!(reaches_home(&world, node.public, "eu").await);
    // Unknown control messages are passed over.
    home.send(json!({"type": "stats", "streams": 3}));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!home.ended.is_cancelled());
}

#[tokio::test]
async fn a_renewal_soon_after_the_last_waits_and_the_newest_is_taken() {
    let world = World::new();
    let mut options = NodeOptions::named("eu-1");
    options.renewal_spacing = Duration::from_secs(1);
    let node = world.start(options, bind(false).await, bundle());
    let now = world.clock.now();
    let hours = |count: u64| pass_lasting(now, Duration::from_secs(count * 3600));
    let mut home = linked(&world, &node, HomeOptions::with_pass(hours(1))).await;
    let expiring = |pass: &serde_json::Value| {
        Some(json!({"type": "expiring", "notAfter": pass["pass"]["notAfter"]}))
    };
    assert_eq!(
        home.next_control(Duration::from_secs(5)).await,
        expiring(&hours(1))
    );
    home.send(json!({"type": "pass", "pass": hours(2)}));
    assert_eq!(
        home.next_control(Duration::from_secs(5)).await,
        expiring(&hours(2))
    );
    // Two more at once: the last is taken when the spacing has passed, and the one between never is.
    home.send(json!({"type": "pass", "pass": hours(3)}));
    home.send(json!({"type": "pass", "pass": hours(4)}));
    assert_eq!(
        home.next_control(Duration::from_secs(5)).await,
        expiring(&hours(4))
    );
    assert_eq!(home.next_control(Duration::from_millis(1500)).await, None);
}

#[tokio::test]
async fn a_renewal_that_cant_be_read_is_older_or_doesnt_hold_is_ignored_and_a_revoked_one_ends_the_link()
 {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let now = world.clock.now();
    let held = pass_lasting(now, Duration::from_secs(3600));
    let mut home = linked(&world, &node, HomeOptions::with_pass(held)).await;
    assert_eq!(
        home.next_control(Duration::from_secs(5))
            .await
            .map(|frame| frame["type"].clone()),
        Some(json!("expiring"))
    );
    // Issued `issued` from now, until two hours on.
    let renewal = |issued: i64, edit: &dyn Fn(&mut serde_json::Value)| {
        signed_pass(|pass| {
            pass["issuedAt"] = json!(now.add_millis(issued).to_string());
            pass["notBefore"] = json!(now.add_millis(issued).to_string());
            pass["notAfter"] = json!(now.add_millis(7_200_000).to_string());
            edit(pass);
        })
    };
    home.send(json!({"type": "pass", "pass": "not a pass"}));
    // Older than the pass the link holds, issued an hour ago.
    home.send(json!({"type": "pass", "pass": renewal(-7_200_000, &|_| {})}));
    // For another region only.
    home.send(json!({"type": "pass", "pass": renewal(0, &|pass| pass["regions"] = json!(["na"]))}));
    // None of those ended the link, or said anything: a revoked one, sent last, ends it.
    home.send(json!({"type": "pass", "pass": renewal(0, &|pass| pass["serial"] = json!("17"))}));
    assert_eq!(
        home.next_control(Duration::from_secs(5)).await,
        Some(json!({"type": "refused", "reason": "revoked"}))
    );
    assert!(home.ends_within(Duration::from_secs(5)).await);
}

#[tokio::test]
async fn a_home_that_floods_the_control_stream_is_closed() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let home = linked(&world, &node, HomeOptions::default()).await;
    for index in 0..120 {
        home.send(json!({"type": "stats", "index": index}));
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!home.ended.is_cancelled(), "a busy minute is still allowed");
    home.send(json!({"type": "stats", "index": 120}));
    assert!(home.ends_within(Duration::from_secs(5)).await);
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_link_closes_total{reason=\"misbehaved\"}")
                .await
                == Some(1.0)
        })
        .await
    );
}

#[tokio::test]
async fn a_pass_that_ends_closes_its_link_with_expired() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let now = world.clock.now();
    let mut home = linked(
        &world,
        &node,
        HomeOptions::with_pass(pass_lasting(now, Duration::from_secs(3600))),
    )
    .await;
    assert_eq!(
        home.next_control(Duration::from_secs(5))
            .await
            .map(|frame| frame["type"].clone()),
        Some(json!("expiring"))
    );
    // A renewal for another home is ignored.
    let other = pass_lasting(now, Duration::from_secs(7200));
    let mut other = other;
    other["pass"]["home"] = json!(format!("home_{}", "cd".repeat(16)));
    home.send(json!({"type": "pass", "pass": other}));
    world.clock.advance(3_600_000);
    assert_eq!(
        home.next_control(Duration::from_secs(5)).await,
        Some(json!({"type": "refused", "reason": "expired"}))
    );
    assert!(home.ends_within(Duration::from_secs(5)).await);
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_link_closes_total{reason=\"expired\"}")
                .await
                == Some(1.0)
        })
        .await
    );
    let error = client(&world, node.public, &home_name("eu"), &[b"h2"], None)
        .await
        .err();
    assert_eq!(
        error.as_ref().and_then(alert_of),
        Some(AlertDescription::UnrecognisedName)
    );
}

#[tokio::test]
async fn a_newer_link_displaces_the_older_one() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let mut first = linked(&world, &node, HomeOptions::default()).await;
    let mut second = linked(&world, &node, HomeOptions::default()).await;
    let second_id = link_id(&second);
    let Some(displaced) = first.next_control(Duration::from_secs(5)).await else {
        panic!("the first link is told");
    };
    assert_eq!(displaced["type"], "displaced");
    assert!(
        displaced["at"]
            .as_str()
            .is_some_and(|at| althar_relay::time::Timestamp::parse(at).is_some())
    );
    assert!(first.ends_within(Duration::from_secs(5)).await);
    assert!(reaches_home(&world, node.public, "eu").await);
    assert!(
        tokio::time::timeout(Duration::from_secs(5), second.clients.recv())
            .await
            .ok()
            .flatten()
            .is_some()
    );
    assert!(first.clients.try_recv().is_err());
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_link_closes_total{reason=\"displaced\"}")
                .await
                == Some(1.0)
                && node.metric("althar_relay_links").await == Some(1.0)
        })
        .await
    );
    // The newer link keeps the home and is told nothing.
    assert!(
        node.node
            .router
            .local(&home_id())
            .is_some_and(|link| link.id == second_id)
    );
    assert_eq!(second.next_control(Duration::from_millis(300)).await, None);
}

#[tokio::test]
async fn an_older_link_that_comes_up_last_is_displaced_and_never_routed_to() {
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    // The older link is welcomed first, and its control stream opens only after the newer link is up.
    let answer = Arc::new(Notify::new());
    let mut older = welcomed(&world, &node, held_back(&answer)).await;
    let mut newer = linked(&world, &node, HomeOptions::default()).await;
    let newer_id = link_id(&newer);
    answer.notify_one();
    let told = older.next_control(Duration::from_secs(5)).await;
    assert_eq!(
        told.as_ref().map(|frame| frame["type"].clone()),
        Some(json!("displaced"))
    );
    assert!(older.ends_within(Duration::from_secs(5)).await);
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_link_closes_total{reason=\"displaced\"}")
                .await
                == Some(1.0)
                && node.metric("althar_relay_links").await == Some(1.0)
        })
        .await
    );
    // The newer link holds the home throughout, counted once, and hears nothing of the older.
    assert!(
        node.node
            .router
            .local(&home_id())
            .is_some_and(|link| link.id == newer_id)
    );
    assert_eq!(node.node.router.held_and_reserved(), 1);
    assert_eq!(newer.next_control(Duration::from_millis(300)).await, None);
    assert!(reaches_home(&world, node.public, "eu").await);
    assert!(
        tokio::time::timeout(Duration::from_secs(5), newer.clients.recv())
            .await
            .ok()
            .flatten()
            .is_some()
    );
    assert!(older.clients.try_recv().is_err());
}

#[tokio::test]
async fn a_link_told_why_it_ends_is_let_go_once_its_home_ends_the_control_stream() {
    let world = World::new();
    let mut options = NodeOptions::named("eu-1");
    options.close_grace = Duration::from_secs(10);
    let node = world.start(options, bind(false).await, bundle());
    let mut first = linked(&world, &node, HomeOptions::default()).await;
    let _second = linked(&world, &node, HomeOptions::default()).await;
    let told = first.next_control(Duration::from_secs(5)).await;
    assert_eq!(
        told.as_ref().map(|frame| frame["type"].clone()),
        Some(json!("displaced"))
    );
    // The home has heard: the node closes the link then, not at the end of its grace.
    first.end_control();
    assert!(first.ends_within(Duration::from_secs(3)).await);
}

/// A TCP pipe that can stop carrying bytes without closing, as a dead network does.
struct Freezer {
    address: SocketAddr,
    frozen: Arc<AtomicBool>,
}

async fn freezer(target: SocketAddr) -> Freezer {
    let Ok(listener) = TcpListener::bind("127.0.0.1:0").await else {
        panic!("a port");
    };
    let Ok(address) = listener.local_addr() else {
        panic!("an address");
    };
    let frozen = Arc::new(AtomicBool::new(false));
    let held = frozen.clone();
    tokio::spawn(async move {
        while let Ok((inbound, _)) = listener.accept().await {
            let Ok(outbound) = TcpStream::connect(target).await else {
                continue;
            };
            let (in_read, in_write) = inbound.into_split();
            let (out_read, out_write) = outbound.into_split();
            for (mut from, mut to) in [
                (
                    Box::new(in_read) as Box<dyn tokio::io::AsyncRead + Send + Unpin>,
                    Box::new(out_write) as Box<dyn tokio::io::AsyncWrite + Send + Unpin>,
                ),
                (Box::new(out_read), Box::new(in_write)),
            ] {
                let frozen = held.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 16 * 1024];
                    loop {
                        let Ok(count) = from.read(&mut buffer).await else {
                            return;
                        };
                        if count == 0 {
                            return;
                        }
                        while frozen.load(Ordering::Relaxed) {
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                        if to.write_all(&buffer[..count]).await.is_err() {
                            return;
                        }
                    }
                });
            }
        }
    });
    Freezer { address, frozen }
}

#[tokio::test]
async fn a_link_whose_pings_go_unanswered_is_closed_as_dead() {
    let world = World::new();
    let mut options = NodeOptions::named("eu-1");
    options.ping = Duration::from_millis(200);
    let node = world.start(options, bind(false).await, bundle());
    let pipe = freezer(node.public).await;
    let home = match link(&world, pipe.address, HomeOptions::default()).await {
        Ok(linked) => linked.home(),
        Err(error) => panic!("{error}"),
    };
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.node.router.count() == 1
        })
        .await
    );
    // Pings are answered while the network carries them.
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(node.node.router.count(), 1);
    pipe.frozen.store(true, Ordering::Relaxed);
    let started = tokio::time::Instant::now();
    assert!(
        eventually(Duration::from_secs(3), || async {
            node.node.router.count() == 0
        })
        .await
    );
    // Two intervals without an acknowledgement, give or take one interval of when the last ping went out.
    assert!(
        started.elapsed() <= Duration::from_millis(1_200),
        "{:?}",
        started.elapsed()
    );
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_link_closes_total{reason=\"dead\"}")
                .await
                == Some(1.0)
        })
        .await
    );
    let error = client(&world, node.public, &home_name("eu"), &[b"h2"], None)
        .await
        .err();
    assert_eq!(
        error.as_ref().and_then(alert_of),
        Some(AlertDescription::UnrecognisedName)
    );
    drop(home);
}
