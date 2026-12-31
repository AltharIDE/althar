//! A workspace's link to Althar's relay (`relayLink`, packages/transport-node/src/relay/relayLink.ts; PROTOCOL.md, section 3):
//! one outbound TLS 1.3 connection, proved with the workspace's relay key and its pass, that then carries HTTP/2 with the
//! roles turned round, the relay opening a stream for each phone it brings ([`super::session`]). It keeps itself up: it links
//! again after a loss, waiting a while that grows, moves off a node that is draining, and stands back for a minute where a
//! newer link of the workspace's took its place.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, Queue, Scope};
use althar_kit::clock::SharedClock;
use althar_relay::frames::{self, PREAMBLE};
use althar_relay::names::{HomeId, Names};
use futures_util::future::BoxFuture;
use hyper::StatusCode;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use super::pass::{Read, RelayKey, read_pass};
use super::session::{self, Ending, RelayStream};
use crate::encoded::whole;

const ALPN: &[u8] = b"althar-link/1";
/// The keying material a link's proof signs, exported from its TLS session (RFC 8446, 7.5).
const EXPORTER: &[u8] = b"EXPORTER-althar-relay-link";
/// Connecting, TLS, the hello and its answer (PROTOCOL.md, section 8); and the relay's control stream after.
pub(super) const LINK_WITHIN: Duration = Duration::from_secs(10);
const RELAY_PORT: u16 = 443;
const BACKOFF_FIRST: u64 = 1_000;
const BACKOFF_MOST: u64 = 60_000;
/// A link up this long has proved itself: the next loss starts the backoff again.
const STEADY: i64 = 60_000;
/// How long a workspace stays off a node that said it is draining.
const AVOID_DRAINING: i64 = 5 * 60_000;
const AVOIDED_MOST: usize = 64;
/// How long a displaced workspace waits before it links again.
const DISPLACED_WAIT: Duration = Duration::from_secs(60);
/// How often the workspace asks again for a pass it still needs.
const ASK_AGAIN: i64 = 60 * 60_000;
/// A pass lasts 72 hours, and the workspace asks for a new one every 12.
const RENEWAL: i64 = 12 * 60 * 60_000;
/// A link drained sooner than this after its welcome counts as lost: a relay can't keep a workspace relinking without a pause.
const DRAINED_TOO_SOON: i64 = 10_000;
/// Events told late are kept so many: a reporter that falls behind loses the oldest.
const EVENTS_KEPT: usize = 64;

/// Why there is no link, or a pass isn't taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    #[error("This relay pass can’t be read. Get a new one for this workspace.")]
    Malformed,
    #[error("This relay pass is for another workspace.")]
    OtherWorkspace,
    #[error("This relay pass is for another relay key.")]
    OtherKey,
    #[error("Use the relay’s domain, such as althar-relay.net.")]
    Domain,
    #[error("This relay pass has ended.")]
    Ended,
    #[error("This relay pass ends before the one the workspace holds.")]
    EndsBefore,
    #[error("This relay pass is too long to send.")]
    TooLong,
    #[error("The workspace refused this connection request.")]
    Certificate,
}

/// Why the workspace needs a new pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassNeed {
    /// Its 12 hours are up.
    Due,
    /// The relay says it is ending.
    Expiring,
    Ended,
    /// The relay took it as ended, or not Althar Cloud's.
    Refused,
    Revoked,
}

/// Why the relay turned a link away (PROTOCOL.md, 3.2): `Other` for a reason this release doesn't know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Protocol,
    Pass,
    Expired,
    Revoked,
    Region,
    Proof,
    Trust,
    Busy,
    Other,
}

impl Refusal {
    fn read(reason: &str) -> Option<Self> {
        let shaped = |byte: u8| byte.is_ascii_lowercase() || byte == b'_';
        if !(1..=32).contains(&reason.len()) || !reason.bytes().all(shaped) {
            return None;
        }
        Some(match reason {
            "protocol" => Self::Protocol,
            "pass" => Self::Pass,
            "expired" => Self::Expired,
            "revoked" => Self::Revoked,
            "region" => Self::Region,
            "proof" => Self::Proof,
            "trust" => Self::Trust,
            "busy" => Self::Busy,
            _ => Self::Other,
        })
    }
}

/// What happens to a link, for the workspace's log and, where it matters, its person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkEvent {
    Linked {
        region: String,
        node: String,
        link: String,
    },
    Lost {
        region: String,
        node: String,
    },
    Unreachable,
    Refused {
        reason: Refusal,
    },
    Expiring {
        not_after: String,
    },
    Draining {
        node: String,
    },
    /// A newer link for this workspace authenticated: another computer holds its relay key.
    Displaced {
        node: String,
        at: Option<String>,
    },
    /// The workspace should get a new pass now. Asked again each hour until one comes.
    NeedsPass {
        why: PassNeed,
    },
    /// No link until a new pass.
    Waiting {
        why: PassNeed,
    },
    Renewed {
        serial: String,
    },
}

/// Hears what happens to a link, one thing after another; the link never waits for it.
pub type Reports = Arc<dyn Fn(LinkEvent) -> BoxFuture<'static, ()> + Send + Sync>;

/// Where a region's nodes are, by its name: its own addresses on 443, unless a test says.
pub type Nodes =
    Arc<dyn Fn(String) -> BoxFuture<'static, io::Result<Vec<SocketAddr>>> + Send + Sync>;

/// Which of the workspace's doors a phone asked for by name (PROTOCOL.md, section 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorAsked {
    Api,
    Workers,
}

/// A phone the relay brings: who it says the phone is, for limits and logs, never as proof of anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayClient {
    pub address: IpAddr,
    pub node: String,
    pub door: DoorAsked,
}

/// Takes a phone's stream, let in already. Dropped untaken, what was held for it is let go of.
pub type Takes = Box<dyn FnOnce(RelayStream) + Send>;

/// Whether the workspace takes a phone: with what takes its stream, or the status it is turned away with.
pub trait AnswersRelay: Send + Sync + 'static {
    fn answer(&self, client: &RelayClient) -> Result<Takes, StatusCode>;
}

/// What a link is made with.
pub struct LinkOptions {
    pub workspace_id: String,
    pub domain: String,
    pub key: Arc<RelayKey>,
    /// The signed pass as it came. It is sent on so: its signature covers every field.
    pub pass: Value,
    pub software: String,
    pub door: Arc<dyn AnswersRelay>,
    pub reports: Reports,
    pub nodes: Option<Nodes>,
    /// Trust only this authority, a test's, rather than those this computer does.
    pub authority: Option<RootCertStore>,
}

/// A pass the workspace holds: as it came, and as it reads.
#[derive(Clone, Debug)]
pub(super) struct Held {
    pub raw: Value,
    pub read: Read,
}

impl Held {
    pub(super) fn serial(&self) -> &str {
        &self.read.pass.serial
    }
}

struct State {
    held: Held,
    /// A renewal that hasn't started yet: the workspace goes on with the pass it holds until it does.
    next: Option<Held>,
    /// A pass the relay refused, by serial, and why: never linked with again.
    refused: Option<(String, PassNeed)>,
    /// Gives the live link's relay a pass, while there is one.
    control: Option<mpsc::Sender<Held>>,
    /// The serial of the last pass the relay said was ending: said once a pass, whatever it repeats.
    expiring_told: Option<String>,
    /// Nodes that said they are draining, until when.
    avoided: HashMap<SocketAddr, i64>,
    /// Drained links still open for their phones.
    retiring: usize,
}

pub(super) struct Shared {
    pub workspace: HomeId,
    pub names: Names,
    workspace_id: String,
    key: Arc<RelayKey>,
    software: String,
    pub door: Arc<dyn AnswersRelay>,
    nodes: Nodes,
    authority: Option<RootCertStore>,
    tls: tokio::sync::OnceCell<Option<Arc<ClientConfig>>>,
    pub clock: SharedClock,
    pub background: Background,
    pub scope: Scope,
    events: Queue<LinkEvent>,
    state: Mutex<State>,
    /// Moved each time the pass changes or the relay refuses it: what waits on the pass wakes.
    changed: watch::Sender<u64>,
}

/// How long to wait before a link is tried again: anywhere up to a second first, doubling to at most a minute. `random` is
/// in [0, 1).
pub fn backoff(attempt: u32, random: f64) -> Duration {
    let most = (BACKOFF_FIRST << attempt.min(6)).min(BACKOFF_MOST);
    Duration::from_millis((random * most as f64) as u64)
}

/// A number in [0, 1); nought where the computer gives no random bytes, which costs only the spread.
fn random() -> f64 {
    let mut bytes = [0_u8; 4];
    let _ = getrandom::fill(&mut bytes);
    f64::from(u32::from_be_bytes(bytes)) / (f64::from(u32::MAX) + 1.0)
}

/// A message as a frame: its length, then its JSON; none past what a frame may hold.
pub(super) fn frame(message: &Value) -> Option<Vec<u8>> {
    let body = message.to_string();
    let length = u32::try_from(body.len()).ok()?;
    if body.len() > frames::MAX_FRAME {
        return None;
    }
    Some([&length.to_be_bytes(), body.as_bytes()].concat())
}

/// The next message: none where the relay closed, or what it sent isn't one.
pub(super) async fn message<R: tokio::io::AsyncRead + Unpin>(
    io: &mut R,
) -> Option<(String, Value)> {
    let body = frames::read(io)
        .await
        .ok()
        .filter(|body| !body.is_empty())?;
    let message: Value = serde_json::from_str(std::str::from_utf8(&body).ok()?).ok()?;
    let kind = message.as_object()?.get("type")?.as_str()?.to_owned();
    Some((kind, message))
}

/// Whether text is a node's name.
pub(super) fn is_node(text: &str) -> bool {
    let shaped = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-');
    (1..=64).contains(&text.len()) && text.bytes().all(shaped)
}

/// The relay's welcome.
pub(super) struct Welcome {
    pub link: String,
    pub node: String,
    pub ping: Duration,
}

/// A link refused as it was made, by why; read from the relay's words of it.
pub(super) fn refusal(message: &Value) -> Option<Refusal> {
    Refusal::read(message["reason"].as_str()?)
}

fn welcome(message: &Value) -> Option<Welcome> {
    let text = |name: &str| message[name].as_str().map(str::to_owned);
    let seconds = whole(&message["pingSeconds"]).filter(|seconds| (1..=300).contains(seconds))?;
    (whole(&message["protocol"]) == Some(1)).then_some(())?;
    Some(Welcome {
        link: text("link").filter(|link| crate::encoded::is_id(link, "lnk"))?,
        node: text("node").filter(|node| is_node(node))?,
        ping: Duration::from_secs(seconds.unsigned_abs()),
    })
}

/// How one attempt went.
enum Attempt {
    /// No node of any region linked: some only because they are being stayed off after draining, where `avoided`.
    Unreachable {
        avoided: bool,
    },
    Refused(Refusal),
    Served {
        region: String,
        node: String,
        address: SocketAddr,
        ending: Ending,
        up_for: i64,
    },
}

/// How one node of a region answered.
enum Opened {
    Unreachable { avoided: bool },
    Refused(Refusal),
    Open(Box<(TlsStream<TcpStream>, Welcome, SocketAddr)>),
}

const UNREACHABLE: Opened = Opened::Unreachable { avoided: false };

/// The link of a workspace's, kept up until its scope closes. Cloning it shares it.
#[derive(Clone)]
pub struct RelayLink(Arc<Shared>);

impl RelayLink {
    /// Keeps a link up in `scope`, from now on.
    pub fn open(
        background: &Background,
        scope: &Scope,
        options: LinkOptions,
    ) -> Result<Self, LinkError> {
        let read = read_pass(
            &options.pass,
            &options.workspace_id,
            options.key.public_key(),
        )?;
        let workspace = HomeId::from_id(&options.workspace_id).ok_or(LinkError::OtherWorkspace)?;
        let names = Names::new(&options.domain).filter(|_| options.domain.len() <= 200);
        let events = Queue::sliding(EVENTS_KEPT);
        let shared = Arc::new(Shared {
            workspace,
            names: names.ok_or(LinkError::Domain)?,
            workspace_id: options.workspace_id,
            key: options.key,
            software: options.software,
            door: options.door,
            nodes: options.nodes.unwrap_or_else(|| Arc::new(system_nodes)),
            authority: options.authority,
            tls: tokio::sync::OnceCell::new(),
            clock: background.clock().clone(),
            background: background.clone(),
            scope: scope.child(),
            events: events.clone(),
            state: Mutex::new(State {
                held: Held {
                    raw: options.pass,
                    read,
                },
                next: None,
                refused: None,
                control: None,
                expiring_told: None,
                avoided: HashMap::new(),
                retiring: 0,
            }),
            changed: watch::Sender::new(0),
        });
        let reports = options.reports;
        background.run("relayLink.reports", scope, |looping| async move {
            while let Ok(event) = looping.take(&events).await {
                looping.round(reports(event)).await;
            }
        });
        let asking = shared.clone();
        background.run("relayLink.pass", scope, |_| async move {
            asking.ask_for_passes().await
        });
        let linking = shared.clone();
        background.run("relayLink.link", scope, |_| async move {
            linking.maintain().await
        });
        Ok(Self(shared))
    }

    /// The serial of the pass the link holds now.
    pub fn serial(&self) -> String {
        self.0.state().held.serial().to_owned()
    }

    /// Takes a renewed pass for the same workspace and key: the live link gives it to the relay, and every link from now on is
    /// made with it.
    pub fn renew(&self, raw: Value) -> Result<(), LinkError> {
        let shared = &self.0;
        let read = read_pass(&raw, &shared.workspace_id, shared.key.public_key())?;
        let now = shared.clock.now_millis();
        if read.not_after <= now {
            return Err(LinkError::Ended);
        }
        {
            let mut state = shared.state();
            let serial = Some(read.pass.serial.as_str());
            if serial == Some(state.held.serial())
                || serial == state.next.as_ref().map(Held::serial)
            {
                return Ok(());
            }
            // One not started yet waits as the next; the workspace links with the newest pass that holds now.
            let starts = read.not_before > now;
            let replaces = if starts {
                state.next.as_ref()
            } else {
                Some(&state.held)
            };
            if replaces.is_some_and(|replaced| read.not_after < replaced.read.not_after) {
                return Err(LinkError::EndsBefore);
            }
            if frame(&json!({ "type": "pass", "pass": raw })).is_none() {
                return Err(LinkError::TooLong);
            }
            let renewal = Held { raw, read };
            if starts {
                state.next = Some(renewal);
            } else {
                let until = renewal.read.not_after;
                state.next.take_if(|next| next.read.not_after <= until);
                state.hold(renewal);
            }
        }
        shared.change();
        Ok(())
    }
}

impl State {
    /// Holds a pass from now on, given to the live link's relay too.
    fn hold(&mut self, pass: Held) {
        if let Some(control) = &self.control {
            // Its queue full, the relay reads nothing of what it is told: it has this one from the next link's hello.
            let _ = control.try_send(pass.clone());
        }
        self.held = pass;
    }

    /// Why the pass held won't link, if it won't.
    fn unusable(&self, now: i64) -> Option<PassNeed> {
        let refused = (self.refused.as_ref()).filter(|(serial, _)| serial == self.held.serial());
        refused
            .map(|(_, why)| *why)
            .or((now >= self.held.read.not_after).then_some(PassNeed::Ended))
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        // Each change of it is whole before the lock is let go of.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self) {
        self.changed.send_modify(|changed| *changed += 1);
    }

    pub(super) fn told(&self, event: LinkEvent) {
        self.events.offer(event);
    }

    /// The next pass, once it has started: the relay is given it, and the workspace links with it from now on.
    fn promote(&self) {
        let now = self.clock.now_millis();
        let started = {
            let mut state = self.state();
            let next = state.next.take_if(|next| now >= next.read.not_before);
            next.map(|next| state.hold(next)).is_some()
        };
        if started {
            self.change();
        }
    }

    /// A pass the relay will take: waits out one that has ended or was refused until a new one comes, and one not started yet.
    async fn usable(&self) -> Held {
        let mut waiting = false;
        loop {
            self.promote();
            let mut changed = self.changed.subscribe();
            let now = self.clock.now_millis();
            let (why, starts) = {
                let state = self.state();
                let starts = state.held.read.not_before;
                match state.unusable(now) {
                    None if now >= starts => return state.held.clone(),
                    why => (why, starts),
                }
            };
            if let Some(why) = why {
                if !waiting {
                    self.told(LinkEvent::Waiting { why });
                }
                waiting = true;
                // It never closes: it is this link's own.
                let _ = changed.changed().await;
            } else {
                tokio::select! {
                    _ = changed.changed() => {}
                    () = self.clock.sleep(millis(starts - now)) => {}
                }
            }
        }
    }

    /// The relay refusing the pass itself: the workspace links with it no more.
    fn refused_pass(&self, reason: Refusal, serial: &str) {
        let why = match reason {
            Refusal::Pass | Refusal::Expired => PassNeed::Refused,
            Refusal::Revoked => PassNeed::Revoked,
            _ => return,
        };
        self.state().refused = Some((serial.to_owned(), why));
        self.change();
    }

    /// Whether the relay's word that a pass is ending is news.
    pub(super) fn is_ending_told(&self, serial: &str) -> bool {
        let mut state = self.state();
        if state.expiring_told.as_deref() == Some(serial) {
            return true;
        }
        state.expiring_told = Some(serial.to_owned());
        false
    }

    /// Lets the live link hear each pass from now on: a renewal that came while it was being made at once, as its hello carried
    /// the pass before it.
    pub(super) fn controlled(&self, passes: mpsc::Sender<Held>, carried: &str) {
        let now = self.clock.now_millis();
        let mut state = self.state();
        if state.held.serial() != carried && now < state.held.read.not_after {
            let _ = passes.try_send(state.held.clone());
        }
        state.control = Some(passes);
    }

    /// Asks for a new pass once the one held is 12 hours old or won't link, and each hour after, until one comes; and moves to
    /// the next one as it starts.
    async fn ask_for_passes(&self) {
        loop {
            self.promote();
            let mut changed = self.changed.subscribe();
            let now = self.clock.now_millis();
            let (why, wake) = {
                let state = self.state();
                let newest = &state.next.as_ref().unwrap_or(&state.held).read;
                let due = newest.issued_at + RENEWAL;
                // A renewal in hand is all the workspace needs until it starts.
                let why = match state.next {
                    Some(_) => None,
                    None => state
                        .unusable(now)
                        .or((now >= due).then_some(PassNeed::Due)),
                };
                let starts = state.next.as_ref().map(|next| next.read.not_before);
                let first = due.min(newest.not_after).min(starts.unwrap_or(i64::MAX));
                (
                    why,
                    if why.is_some() {
                        ASK_AGAIN
                    } else {
                        first - now
                    },
                )
            };
            if let Some(why) = why {
                self.told(LinkEvent::NeedsPass { why });
            }
            tokio::select! {
                _ = changed.changed() => {}
                () = self.clock.sleep(millis(wake)) => {}
            }
        }
    }

    async fn tls(&self) -> Option<Arc<ClientConfig>> {
        let made = self.tls.get_or_init(|| async {
            let roots = match &self.authority {
                Some(authority) => authority.clone(),
                // Reads the disk; what asks waits for it.
                None => tokio::task::spawn_blocking(althar_web::trusted)
                    .await
                    .ok()?,
            };
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let mut config = ClientConfig::builder_with_provider(provider)
                .with_protocol_versions(&[&rustls::version::TLS13])
                .ok()?
                .with_root_certificates(roots)
                .with_no_client_auth();
            config.alpn_protocols = vec![ALPN.to_vec()];
            Some(Arc::new(config))
        });
        made.await.clone()
    }

    /// One node of one region, through the hello.
    async fn open(&self, region: &str, pass: &Held, any_node: bool) -> Opened {
        tokio::select! {
            biased;
            // A peer that breaks the protocol is as good as out of reach; what it sent is never shown.
            opened = self.hello(region, pass, any_node) => opened.unwrap_or(UNREACHABLE),
            () = self.clock.sleep(LINK_WITHIN) => UNREACHABLE,
        }
    }

    async fn hello(&self, region: &str, pass: &Held, any_node: bool) -> Option<Opened> {
        let now = self.clock.now_millis();
        let found = (self.nodes)(format!("{region}.{}", self.names.domain()))
            .await
            .ok()?;
        let fresh: Vec<SocketAddr> = {
            let mut state = self.state();
            state.avoided.retain(|_, until| *until > now);
            let fresh = found
                .iter()
                .filter(|node| !state.avoided.contains_key(node));
            fresh.copied().collect()
        };
        // Where every node is one the workspace is staying off, as a self-hosted relay's only one after it drained, they are
        // tried anyway once a backoff has passed, rather than waiting out the five minutes.
        let choices = if fresh.is_empty() && any_node {
            &found
        } else {
            &fresh
        };
        if choices.is_empty() {
            let avoided = !found.is_empty();
            return Some(Opened::Unreachable { avoided });
        }
        // Any of the region's nodes: the relay routes a phone to whichever holds the link.
        let address = *choices.get((random() * choices.len() as f64) as usize)?;
        let name = ServerName::try_from(self.names.link(region)).ok()?;
        let socket = TcpStream::connect(address).await.ok()?;
        let _ = socket.set_nodelay(true);
        let connector = TlsConnector::from(self.tls().await?);
        let mut stream = connector.connect(name, socket).await.ok()?;
        let session = stream.get_ref().1;
        if session.alpn_protocol() != Some(ALPN) {
            return None;
        }
        let exported = session.export_keying_material([0_u8; 32], EXPORTER, None);
        let hello = frame(&json!({
            "type": "hello",
            "protocols": [1],
            "pass": pass.raw,
            "proof": self.key.proof(&exported.ok()?),
            "software": self.software,
        }))?;
        stream
            .write_all(&[PREAMBLE.as_slice(), &hello].concat())
            .await
            .ok()?;
        stream.flush().await.ok()?;
        let (kind, answer) = message(&mut stream).await?;
        Some(match kind.as_str() {
            "refused" => Opened::Refused(refusal(&answer)?),
            "welcome" => Opened::Open(Box::new((stream, welcome(&answer)?, address))),
            _ => return None,
        })
    }

    /// Each region in the pass's order, until one links or turns the workspace away.
    async fn once(self: &Arc<Self>, pass: &Held, any_node: bool) -> Attempt {
        let mut avoided_only = false;
        for region in &pass.read.pass.regions {
            match self.open(region, pass, any_node).await {
                Opened::Unreachable { avoided } => avoided_only |= avoided,
                Opened::Refused(reason) => return Attempt::Refused(reason),
                Opened::Open(opened) => {
                    let (stream, welcome, address) = *opened;
                    let node = welcome.node.clone();
                    let served = session::serve(self, stream, welcome, region, pass.clone());
                    let (ending, up_for) = served.await;
                    self.state().control = None;
                    return Attempt::Served {
                        region: region.clone(),
                        node,
                        address,
                        ending,
                        up_for,
                    };
                }
            }
        }
        Attempt::Unreachable {
            avoided: avoided_only,
        }
    }

    /// Takes a place among the drained links kept for their phones, where there is one.
    pub(super) fn retires(&self, most: usize) -> bool {
        let mut state = self.state();
        let room = state.retiring < most;
        state.retiring += usize::from(room);
        room
    }

    pub(super) fn retired(&self) {
        self.state().retiring -= 1;
    }

    async fn maintain(self: &Arc<Self>) {
        let mut attempt = 0;
        let mut any_node = false;
        loop {
            let pass = self.usable().await;
            let went = self.once(&pass, any_node).await;
            any_node = matches!(went, Attempt::Unreachable { avoided: true });
            let again = match went {
                Attempt::Unreachable { .. } => {
                    self.told(LinkEvent::Unreachable);
                    true
                }
                Attempt::Refused(reason) => {
                    self.told(LinkEvent::Refused { reason });
                    self.refused_pass(reason, pass.serial());
                    true
                }
                Attempt::Served {
                    region,
                    node,
                    address,
                    ending,
                    up_for,
                } => match ending {
                    Ending::Draining => {
                        self.told(LinkEvent::Draining { node });
                        let until = self.clock.now_millis() + AVOID_DRAINING;
                        let mut state = self.state();
                        if state.avoided.len() < AVOIDED_MOST {
                            state.avoided.insert(address, until);
                        }
                        // Off to another node at once, the backoff started again; but not for a link drained as soon as it
                        // was made.
                        let steady = up_for >= DRAINED_TOO_SOON;
                        attempt = if steady { 0 } else { attempt };
                        !steady
                    }
                    Ending::Displaced { at } => {
                        self.told(LinkEvent::Displaced { node, at });
                        attempt = 0;
                        self.clock.sleep(DISPLACED_WAIT).await;
                        false
                    }
                    Ending::Refused { reason, serial } => {
                        self.told(LinkEvent::Refused { reason });
                        self.refused_pass(reason, &serial);
                        true
                    }
                    Ending::Lost { .. } => {
                        self.told(LinkEvent::Lost { region, node });
                        attempt = if up_for >= STEADY { 0 } else { attempt };
                        true
                    }
                },
            };
            if again {
                let wait = backoff(attempt, random());
                attempt = attempt.saturating_add(1);
                self.clock.sleep(wait).await;
            }
        }
    }
}

fn millis(millis: i64) -> Duration {
    Duration::from_millis(u64::try_from(millis).unwrap_or(0))
}

fn system_nodes(host: String) -> BoxFuture<'static, io::Result<Vec<SocketAddr>>> {
    Box::pin(async move { Ok(tokio::net::lookup_host((host, RELAY_PORT)).await?.collect()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_anywhere_up_to_a_second_first_doubling_to_a_minute() {
        for (attempt, random, waits) in [
            (0, 0.0, 0),
            (0, 0.5, 500),
            (3, 0.5, 4_000),
            (6, 0.5, 30_000),
            (60, 0.999, 59_940),
        ] {
            assert_eq!(backoff(attempt, random), Duration::from_millis(waits));
        }
        assert!((0..100).all(|_| (0.0..1.0).contains(&random())));
    }

    #[test]
    fn reads_the_relays_answer_strictly() {
        let good = json!({ "protocol": 1, "link": format!("lnk_{}", "a".repeat(32)), "node": "eu-1", "pingSeconds": 15 });
        assert!(welcome(&good).is_some());
        for (name, value) in [
            ("protocol", json!(2)),
            ("link", json!("lnk_1")),
            ("node", json!("eu 1")),
            ("node", json!("")),
            ("pingSeconds", json!(0)),
            ("pingSeconds", json!(301)),
            ("pingSeconds", json!(1.5)),
        ] {
            let mut bad = good.clone();
            bad[name] = value.clone();
            assert!(welcome(&bad).is_none(), "{name}: {value}");
        }
        assert_eq!(refusal(&json!({ "reason": "busy" })), Some(Refusal::Busy));
        assert_eq!(refusal(&json!({ "reason": "moved" })), Some(Refusal::Other));
        assert_eq!(refusal(&json!({ "reason": "No\n" })), None);
    }
}
