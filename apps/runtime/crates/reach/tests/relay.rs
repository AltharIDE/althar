//! The workspace and the real relay together (packages/runtime/tests/relay/interop.test.ts and packages/transport-node/tests/
//! relay/relayLink.test.ts): the relay's own node on loopback, the workspace's link and door as the runtime runs them, and a
//! phone through both.

#[path = "../../../../relay/tests/common/mod.rs"]
#[allow(clippy::disallowed_methods, reason = "the relay's own tests' helpers")]
mod common;
#[path = "support/home.rs"]
mod support;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SteppedClock;
use althar_rt_reach::certificates::Served;
use althar_rt_reach::door::{ServesApi, SocketIn, SocketOut};
use althar_rt_reach::identities::Registration;
use althar_rt_reach::network::Listens;
use althar_rt_reach::relay::link::{LinkEvent, PassNeed, Refusal};
use althar_rt_reach::relay::pass::RelayKey;
use althar_rt_reach::relay::{RelayOptions, Renews, ServedRelay};
use althar_wire::generated::{ClientIdentity, RegisteredClientRole};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::{
    DOMAIN, HomeOptions, NodeOptions, TestNode, World, bind, eventually, home_id, home_name,
    pass_lasting, signed_bundle, signed_pass, vectors,
};
use futures_util::future::BoxFuture;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};
use support::{Home, home_of};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const SOON: Duration = Duration::from_secs(10);

/// Holds each device it is given until its connection closes.
struct Holds;

impl ServesApi for Holds {
    fn serve(
        &self,
        _: ClientIdentity,
        mut incoming: SocketIn,
        _: SocketOut,
    ) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            use althar_protocol::frames::Incoming as _;
            while let Ok(Some(_)) = incoming.next().await {}
        })
    }
}

/// A workspace that is the vectors' home, on a clock that stands where the relay's does.
struct Linking {
    home: Home,
    on: Listens,
    scope: Scope,
    events: Arc<Mutex<Vec<LinkEvent>>>,
    nodes: Arc<Mutex<Vec<SocketAddr>>>,
    /// The pass its cloud has for it.
    passes: Arc<Mutex<Option<Value>>>,
    /// How many times it was asked for one.
    asked: Arc<AtomicUsize>,
}

async fn linking() -> Linking {
    let home = home_of(&home_id().to_string()).await;
    let background = Background::new(home.clock.shared());
    let on = Listens {
        identities: home.identities.clone(),
        pairings: home.pairings.clone(),
        serves: Arc::new(Holds),
        clock: home.clock.shared(),
        background,
    };
    Linking {
        home,
        on,
        scope: Scope::new(),
        events: Arc::default(),
        nodes: Arc::default(),
        passes: Arc::default(),
        asked: Arc::default(),
    }
}

impl Linking {
    async fn serve(&self, world: &World, pass: Value) -> ServedRelay {
        let (events, nodes, passes) =
            (self.events.clone(), self.nodes.clone(), self.passes.clone());
        let asked = self.asked.clone();
        let renews: Renews = Arc::new(move || {
            asked.fetch_add(1, Ordering::Relaxed);
            let next = passes.lock().unwrap().clone();
            Box::pin(std::future::ready(next))
        });
        let seed = vectors()["keys"]["home"]["seed"]
            .as_str()
            .unwrap()
            .to_owned();
        let (certificate, key) = world.home_certificate.clone();
        let options = RelayOptions {
            served: Served {
                certificate: certificate.into_bytes(),
                key: key.into_bytes(),
                authority: None,
            },
            domain: DOMAIN.to_owned(),
            key: Arc::new(RelayKey::of(&URL_SAFE_NO_PAD.decode(seed).unwrap()).unwrap()),
            pass,
            software: "althar test".to_owned(),
            renews: Some(renews),
            reports: Arc::new(move |event| {
                events.lock().unwrap().push(event);
                Box::pin(std::future::ready(()))
            }),
            workers: None,
            nodes: Some(Arc::new(move |_| {
                let nodes = nodes.lock().unwrap().clone();
                Box::pin(std::future::ready(Ok(nodes)))
            })),
            authority: Some(world.public.roots()),
        };
        ServedRelay::open(&self.on, &self.scope, options)
            .await
            .unwrap()
    }

    fn at(&self, nodes: &[&TestNode]) {
        *self.nodes.lock().unwrap() = nodes.iter().map(|node| node.public).collect();
    }

    fn heard(&self, is: impl Fn(&LinkEvent) -> bool) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|event| is(event))
            .count()
    }

    /// Waits until so many events of a kind have been heard.
    async fn hears(&self, times: usize, is: impl Fn(&LinkEvent) -> bool + Copy) {
        let heard = eventually(SOON, || async move { self.heard(is) >= times }).await;
        assert!(heard, "{:?}", self.events.lock().unwrap());
    }

    /// Moves the clock on by so much at a time until something is so: on a busy computer a loop may not sleep yet as the clock
    /// first moves, and is woken by a later move.
    async fn moves_until(&self, by: Duration, so: impl Fn() -> bool) {
        for _ in 0..60 {
            step(&self.home.clock, by).await;
            if eventually(Duration::from_millis(100), || std::future::ready(so())).await {
                return;
            }
        }
        panic!("{:?}", self.events.lock().unwrap());
    }
}

fn linked(event: &LinkEvent) -> bool {
    matches!(event, LinkEvent::Linked { .. })
}

async fn node(world: &World, name: &'static str, bundle: Vec<u8>) -> TestNode {
    let mut options = NodeOptions::named(name);
    // Pinged seldom, as the workspace's clock goes on in leaps here, and two pings unanswered are a dead link.
    options.ping = Duration::from_secs(300);
    world.start(options, bind(false).await, Some(bundle))
}

fn trust() -> Vec<u8> {
    signed_bundle(|_| {})
}

/// Until whatever was sent has gone round: steps the clock by nothing, as what waits on the network isn't on it.
async fn step(clock: &SteppedClock, by: Duration) {
    tokio::time::sleep(Duration::from_millis(100)).await;
    clock.advance(by).await;
}

/// A request through the relay by the workspace's name there: its status, or none where the connection was dropped.
async fn asks(
    world: &World,
    node: &TestNode,
    name: &str,
    request: String,
) -> Option<(u16, String)> {
    let stream = common::client(world, node.public, name, &[b"http/1.1"], None).await;
    let mut stream = stream.ok()?;
    stream.write_all(request.as_bytes()).await.ok()?;
    let mut said = Vec::new();
    let mut piece = [0_u8; 4096];
    while !said.windows(4).any(|four| four == b"\r\n\r\n") || said.ends_with(b"\r\n\r\n") {
        let read = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut piece)).await;
        match read {
            Ok(Ok(read)) if read > 0 => said.extend_from_slice(&piece[..read]),
            _ => break,
        }
    }
    let said = String::from_utf8_lossy(&said).into_owned();
    let status = said.split(' ').nth(1)?.parse().ok()?;
    let body = said.split("\r\n\r\n").nth(1).unwrap_or_default();
    Some((status, body.to_owned()))
}

fn get(path: &str, host: &str, more: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nhost: {host}\r\n{more}\r\n")
}

fn post(path: &str, host: &str, body: &Value) -> String {
    let body = body.to_string();
    let length = body.len();
    format!(
        "POST {path} HTTP/1.1\r\nhost: {host}\r\ncontent-type: application/json\r\ncontent-length: {length}\r\n\r\n{body}"
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_paired_phone_comes_through_to_the_api_and_to_nothing_else() {
    let (world, linking) = (World::new(), linking().await);
    let node = node(&world, "eu-1", trust()).await;
    linking.at(&[&node]);
    let served = linking.serve(&world, signed_pass(|_| {})).await;
    linking.hears(1, linked).await;
    let name = home_name("eu");
    assert_eq!(linking.home.pairings.relays()[0], name);

    let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let phone = Registration {
        name: "Phone".to_owned(),
        public_key: URL_SAFE_NO_PAD.encode(key.public_key()),
        role: RegisteredClientRole::Socket,
    };
    let phone = linking.home.identities.register(&phone).await.unwrap();
    let asked = json!({ "homeId": home_id().to_string(), "deviceId": phone.device_id });
    let path = "/v1/connections/challenge";
    let (status, body) = asks(&world, &node, &name, post(path, &name, &asked))
        .await
        .unwrap();
    assert_eq!(status, 200, "{body}");
    let challenge: Value = serde_json::from_str(&body).unwrap();
    let said = ["apiVersion", "nonce", "expiresAt"].map(|field| challenge[field].clone());
    let [version, nonce, expires] = said;
    let message = json!([
        "althar.client.authentication",
        1,
        home_id().to_string(),
        phone.device_id,
        version,
        nonce,
        expires
    ]);
    let signature = URL_SAFE_NO_PAD.encode(key.sign(message.to_string().as_bytes()));
    let proof = json!({ "challenge": challenge, "signature": signature }).to_string();
    let upgrade = format!(
        "connection: Upgrade\r\nupgrade: websocket\r\nsec-websocket-version: 13\r\nsec-websocket-key: YSBtYWRlLXVwIGtleSAxNg==\r\nauthorization: Althar-Device {}\r\n",
        URL_SAFE_NO_PAD.encode(proof)
    );
    let through = async |host: &str, path: &str, more: &str| {
        asks(&world, &node, &name, get(path, host, more))
            .await
            .map(|(status, _)| status)
    };
    // The proof is spent as it is used, and only by a request for this name.
    assert_eq!(
        through("elsewhere.test", "/v1/api", &upgrade).await,
        Some(403)
    );
    assert_eq!(through(&name, "/v1/api", &upgrade).await, Some(101));
    assert_eq!(through(&name, "/v1/api", &upgrade).await, Some(403));
    // What the workspace's own network has isn't behind this door.
    for path in ["/v1/info", "/v1/pairing/complete", path] {
        assert_eq!(through(&name, path, "").await, Some(404), "{path}");
    }
    let pairing = post("/v1/pairing/complete", &name, &json!({}));
    assert_eq!(asks(&world, &node, &name, pairing).await.unwrap().0, 404);
    assert_eq!(through(&name, "/v1/other", &upgrade).await, Some(404));

    served.close().await;
    assert!(linking.home.pairings.relays().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_revoked_pass_links_no_more_until_another_comes() {
    let (world, linking) = (World::new(), linking().await);
    let node = node(
        &world,
        "eu-1",
        signed_bundle(|bundle| bundle["revoked"]["serials"] = json!(["1842003"])),
    )
    .await;
    linking.at(&[&node]);
    let _served = linking.serve(&world, signed_pass(|_| {})).await;
    let revoked = |event: &LinkEvent| {
        *event
            == LinkEvent::Refused {
                reason: Refusal::Revoked,
            }
    };
    linking.hears(1, revoked).await;
    let needs = |event: &LinkEvent| {
        *event
            == LinkEvent::NeedsPass {
                why: PassNeed::Revoked,
            }
    };
    linking.hears(1, needs).await;
    let clock = linking.home.clock.clone();
    step(&clock, Duration::from_secs(1)).await;
    linking
        .hears(1, |event| {
            *event
                == LinkEvent::Waiting {
                    why: PassNeed::Revoked,
                }
        })
        .await;
    // Not tried again, however long it waits, but asked for each hour.
    step(&clock, Duration::from_secs(60)).await;
    assert_eq!(linking.heard(revoked), 1);
    let hour = Duration::from_secs(3_600);
    linking
        .moves_until(hour, || linking.heard(needs) >= 2)
        .await;
    assert_eq!(linking.heard(revoked), 1);
    let renewed = signed_pass(|pass| pass["serial"] = json!("1842004"));
    *linking.passes.lock().unwrap() = Some(renewed);
    linking
        .moves_until(hour, || linking.heard(linked) >= 1)
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_renewed_pass_is_given_to_the_relay_and_another_workspaces_is_not_taken() {
    let (world, linking) = (World::new(), linking().await);
    let node = node(&world, "eu-1", trust()).await;
    linking.at(&[&node]);
    let now = common::at(common::NOW);
    let lasts = |hours: u64, serial: &str| {
        let pass = pass_lasting(now, Duration::from_secs(hours * 3_600));
        let mut pass = pass["pass"].clone();
        pass["serial"] = json!(serial);
        signed_pass(|own| *own = pass)
    };
    let _served = linking.serve(&world, lasts(5, "1")).await;
    linking.hears(1, linked).await;
    // It ends within six hours, so the relay says so, and the workspace looks for another: one that ends before is none.
    let expiring = |event: &LinkEvent| matches!(event, LinkEvent::Expiring { .. });
    linking.hears(1, expiring).await;
    *linking.passes.lock().unwrap() = Some(lasts(4, "2"));
    // A minute at a time, so its pings are answered on the way.
    let looked = Duration::from_secs(60);
    // One asked for as it was put there may have found nothing yet; the next finds it.
    let asked = linking.asked.load(Ordering::Relaxed) + 2;
    linking
        .moves_until(looked, || linking.asked.load(Ordering::Relaxed) >= asked)
        .await;
    *linking.passes.lock().unwrap() = Some(lasts(70, "3"));
    let renewed = |event: &LinkEvent| matches!(event, LinkEvent::Renewed { .. });
    linking
        .moves_until(looked, || linking.heard(renewed) >= 1)
        .await;
    let events = linking.events.lock().unwrap().clone();
    assert!(
        events.contains(&LinkEvent::Renewed {
            serial: "3".to_owned()
        }),
        "{events:?}"
    );
    assert_eq!(linking.heard(renewed), 1);
    let taken = eventually(SOON, || async {
        let line = "althar_relay_pass_renewals_total{result=\"ok\"}";
        node.metric(line).await.is_none_or(|taken| taken >= 1.0)
    });
    assert!(taken.await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_draining_node_is_left_for_another_and_a_newer_link_stood_back_from() {
    let (world, linking) = (World::new(), linking().await);
    let mut first = node(&world, "eu-1", trust()).await;
    linking.at(&[&first]);
    let _served = linking.serve(&world, signed_pass(|_| {})).await;
    linking.hears(1, linked).await;
    // Up long enough that a drained link isn't one a relay keeps making.
    step(&linking.home.clock, Duration::from_secs(12)).await;
    let second = node(&world, "eu-2", trust()).await;
    linking.at(&[&first, &second]);
    if let Some(running) = &first.running {
        running.drain();
    }
    linking.hears(2, linked).await;
    let to = |name: &'static str| move |event: &LinkEvent| matches!(event, LinkEvent::Linked { node, .. } if node == name);
    assert_eq!(linking.heard(to("eu-2")), 1);
    first.stop().await;

    // Another computer with the same key takes its place: it says so, and waits a minute before it links again.
    let _other = common::linked(&world, &second, HomeOptions::default()).await;
    let displaced = |event: &LinkEvent| matches!(event, LinkEvent::Displaced { node, at: Some(_) } if node == "eu-2");
    linking.hears(1, displaced).await;
    step(&linking.home.clock, Duration::from_secs(59)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(linking.heard(linked), 2);
    linking
        .moves_until(Duration::from_secs(1), || linking.heard(linked) >= 3)
        .await;
}
