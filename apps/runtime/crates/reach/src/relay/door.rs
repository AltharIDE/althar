//! The workspace's door for phones that come through the relay (`openRelayedDoor`, packages/runtime/src/api/clients/
//! relayedDoor.ts; PROTOCOL.md, section 9). Behind it are only the challenge and the API: pairing and the workspace's info
//! stay on its own network, so the relay never introduces a device.
//!
//! Anyone who knows the workspace's relay name can knock, and the name is in the clear in every phone's TLS. So no number of
//! strangers may keep out a phone that has proved its key: a stream past the device proof is never let go to make room, and a
//! full door makes room by letting go of one that isn't, the oldest of whichever network holds the most of them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use althar_kit::background::{Background, First, Scope};
use althar_kit::clock::SharedClock;
use futures_util::future::BoxFuture;
use hyper::header::{HOST, HeaderMap, ORIGIN};
use hyper::{Method, StatusCode};
use rustls::ServerConfig;
use serde_json::json;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

use super::link::{AnswersRelay, DoorAsked, RelayClient, Takes};
use super::session::RelayStream;
use crate::certificates::Served;
use crate::door::{
    Answer, Asked, Door, Doorway, Ground, Turned, Visitor, challenge, reply, text_of,
};
use crate::identities::ClientIdentities;
use crate::network::{Listens, NotListening, requests, tls_config};
use crate::pairings::DevicePairings;

/// Streams the relay may hold open to this workspace at once, of the 256 a link allows.
const MAX_RELAYED: usize = 64;
/// Of those, from one phone's address.
const PER_CLIENT: usize = 8;
/// New streams from one address a minute: above the relay's own 20, so the relay's limit is the one a phone meets.
const PER_MINUTE: u32 = 30;
const MINUTE: i64 = 60_000;
/// Addresses and networks remembered; past this, the least recently seen with nothing open is forgotten.
const REMEMBERED: usize = 256;
/// For TLS through a stream the relay brought, in milliseconds.
const HANDSHAKE_WITHIN: i64 = 10_000;
/// From the relay's stream to the API, through TLS, the request and the upgrade; or the challenge answered.
const THROUGH_WITHIN: i64 = 20_000;
const SWEEPS_EVERY: Duration = Duration::from_secs(1);
/// Requests one stream may make.
const REQUESTS_EACH: u32 = 4;

/// The workspace's door for its workers: its worker listener, which takes a connection whose TLS hasn't begun and runs it as
/// one on its port, mutual TLS and all.
pub trait TakesWorkers: Send + Sync + 'static {
    /// Whether the workspace takes workers now.
    fn takes(&self) -> bool;
    /// Runs one until it closes; `verified` once the worker's certificate is checked.
    fn take(
        &self,
        stream: RelayStream,
        verified: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'static, ()>;
}

/// An address, an IPv4 one in IPv6 dress as itself.
fn plain(address: IpAddr) -> IpAddr {
    address.to_canonical()
}

fn prefix(address: Ipv6Addr, groups: usize) -> String {
    let groups: Vec<String> = (address.segments().iter().take(groups))
        .map(|group| format!("{group:x}"))
        .collect();
    format!("{}::/{}", groups.join(":"), groups.len() * 16)
}

/// Whose limits a relayed phone counts against: its address, or its network's /64 for IPv6, which a phone is given whole, so
/// one stranger can't take a fresh address for each try.
pub fn client_key(address: IpAddr) -> String {
    match plain(address) {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => prefix(address, 4),
    }
}

/// The network a relayed phone's address belongs to, for sharing out a full door: an IPv6 /48, the most one site is given, or
/// an IPv4 address, which already costs a stranger one each.
pub fn network_key(address: IpAddr) -> String {
    match plain(address) {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => prefix(address, 3),
    }
}

/// What the door has seen of an address or a network this minute, and holds of it now.
struct Seen {
    until: i64,
    count: u32,
    open: usize,
    /// Of those open, the ones not yet past the device proof.
    waiting: usize,
    turn: u64,
}

#[derive(Default)]
struct Known {
    seen: HashMap<String, Seen>,
    turns: u64,
}

impl Known {
    /// What is known of a key, seen now; a new one makes room by forgetting the least recently seen with nothing open. None
    /// where all it remembers are open, which are never so many.
    fn of(&mut self, key: &str, now: i64) -> Option<&mut Seen> {
        if !self.seen.contains_key(key) && self.seen.len() >= REMEMBERED {
            let quiet = self.seen.iter().filter(|(_, seen)| seen.open == 0);
            let oldest = quiet.min_by_key(|(_, seen)| seen.turn)?.0.clone();
            self.seen.remove(&oldest);
        }
        self.turns += 1;
        let seen = self.seen.entry(key.to_owned()).or_insert(Seen {
            until: now + MINUTE,
            count: 0,
            open: 0,
            waiting: 0,
            turn: 0,
        });
        seen.turn = self.turns;
        if seen.until <= now {
            seen.until = now + MINUTE;
            seen.count = 0;
        }
        Some(seen)
    }

    fn waiting(&self, key: &str) -> usize {
        self.seen.get(key).map_or(0, |seen| seen.waiting)
    }
}

/// A stream the door took, from its answer until it closes.
struct Relayed {
    client: String,
    network: String,
    at: i64,
    /// Its TLS is through.
    secure: bool,
    /// Past the device proof, and the API's: never let go to make room.
    through: bool,
    cut: CancellationToken,
}

struct State {
    open: bool,
    names: HashSet<String>,
    /// What the door holds, oldest first.
    held: BTreeMap<u64, Relayed>,
    taken: u64,
    clients: Known,
    networks: Known,
}

impl State {
    fn open(names: &[String]) -> Self {
        Self {
            open: true,
            names: lower(names),
            held: BTreeMap::new(),
            taken: 0,
            clients: Known::default(),
            networks: Known::default(),
        }
    }

    fn seen(&mut self, client: &str, network: &str) -> impl Iterator<Item = &mut Seen> {
        let client = self.clients.seen.get_mut(client);
        client
            .into_iter()
            .chain(self.networks.seen.get_mut(network))
    }

    /// Takes a stream from this address, making room for it where the door is full: its number, and what cuts it. Turned away
    /// where the address holds too many or asks too often, and where every stream held is past the device proof.
    fn take(&mut self, address: IpAddr, now: i64) -> Result<(u64, CancellationToken), StatusCode> {
        let full = StatusCode::SERVICE_UNAVAILABLE;
        let (client, network) = (client_key(address), network_key(address));
        let by_client = self.clients.of(&client, now).ok_or(full)?;
        let too_many = by_client.count >= PER_MINUTE || by_client.open >= PER_CLIENT;
        self.networks.of(&network, now).ok_or(full)?;
        if too_many {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        // Full only when every stream it holds is past the device proof.
        if self.held.len() >= MAX_RELAYED && !self.make_room() {
            return Err(full);
        }
        if let Some(by_client) = self.clients.seen.get_mut(&client) {
            by_client.count += 1;
        }
        for seen in self.seen(&client, &network) {
            seen.open += 1;
            seen.waiting += 1;
        }
        self.taken += 1;
        let (id, cut) = (self.taken, CancellationToken::new());
        let stream = Relayed {
            client,
            network,
            at: now,
            secure: false,
            through: false,
            cut: cut.clone(),
        };
        self.held.insert(id, stream);
        Ok((id, cut))
    }

    /// Lets go of each stream that takes too long.
    fn sweep(&mut self, now: i64) {
        let late = self.held.iter().filter(|(_, stream)| {
            let for_long = now - stream.at;
            !stream.through
                && (for_long >= THROUGH_WITHIN || (!stream.secure && for_long >= HANDSHAKE_WITHIN))
        });
        let late: Vec<u64> = late.map(|(id, _)| *id).collect();
        for id in late {
            self.release(id);
        }
    }

    /// Forgets a stream, once, and lets it go.
    fn release(&mut self, id: u64) {
        let Some(stream) = self.held.remove(&id) else {
            return;
        };
        stream.cut.cancel();
        for seen in self.seen(&stream.client, &stream.network) {
            seen.open -= 1;
            seen.waiting -= usize::from(!stream.through);
        }
    }

    /// Past the device proof.
    fn through(&mut self, id: u64) {
        let Some(stream) = self.held.get_mut(&id).filter(|stream| !stream.through) else {
            return;
        };
        (stream.secure, stream.through) = (true, true);
        let (client, network) = (stream.client.clone(), stream.network.clone());
        for seen in self.seen(&client, &network) {
            seen.waiting -= 1;
        }
    }

    /// Room for one more, made from the streams not past the device proof: the oldest of the network, then the address,
    /// holding most.
    fn make_room(&mut self) -> bool {
        let mut chosen: Option<(u64, (usize, usize))> = None;
        for (id, stream) in self.held.iter().filter(|(_, stream)| !stream.through) {
            let holds = (
                self.networks.waiting(&stream.network),
                self.clients.waiting(&stream.client),
            );
            if chosen.is_none_or(|(_, most)| holds > most) {
                chosen = Some((*id, holds));
            }
        }
        chosen.map(|(id, _)| self.release(id)).is_some()
    }
}

struct Shared {
    doorway: Arc<Doorway<OwnDoor>>,
    pairings: DevicePairings,
    state: Mutex<State>,
    config: RwLock<Arc<ServerConfig>>,
    pin: String,
    workers: Option<Arc<dyn TakesWorkers>>,
    clock: SharedClock,
    background: Background,
    scope: Scope,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        // Each change of it is whole before the lock is let go of.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn takes_workers(&self) -> bool {
        self.workers.as_ref().is_some_and(|workers| workers.takes())
    }
}

/// The relayed door, open until it is closed. Cloning it shares it.
#[derive(Clone)]
pub struct RelayedDoor(Arc<Shared>);

/// What of a request is its own at this door.
struct OwnDoor {
    identities: ClientIdentities,
}

impl Door for OwnDoor {
    fn addressed(&self, visitor: &Visitor, headers: &HeaderMap) -> bool {
        let Some(name) = &visitor.name else {
            return false;
        };
        let host = text_of(headers, &HOST).unwrap_or_default().to_lowercase();
        let its = host.strip_suffix(":443").unwrap_or(&host) == name;
        let origin = format!("https://{name}");
        let mut origins = headers.get_all(ORIGIN).iter();
        its && origins.all(|given| given.as_bytes().eq_ignore_ascii_case(origin.as_bytes()))
    }

    fn answer(&self, asked: Asked) -> BoxFuture<'_, Result<Answer, Turned>> {
        Box::pin(async move {
            if !asked.is(&Method::POST, "/v1/connections/challenge") {
                return Ok(reply(
                    StatusCode::NOT_FOUND,
                    &json!({ "error": "NotFound" }),
                ));
            }
            if !asked.sends_json() {
                return Err(Turned::Away);
            }
            challenge(&self.identities, asked).await
        })
    }

    /// Each stream carries one request at a time, so the door's own cap is the one that counts, and letting go frees it.
    fn at_once(&self) -> usize {
        MAX_RELAYED
    }

    fn elsewhere(&self) -> StatusCode {
        StatusCode::NOT_FOUND
    }
}

/// A stream's place at the door, let go of as it is dropped.
struct Place {
    door: Arc<Shared>,
    id: u64,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.door.state().release(self.id);
    }
}

impl RelayedDoor {
    /// Opens it: pairing codes and connections say `names` from then on.
    pub fn open(
        on: &Listens,
        scope: &Scope,
        served: &Served,
        names: Vec<String>,
        workers: Option<Arc<dyn TakesWorkers>>,
    ) -> Result<Self, NotListening> {
        let ground = Ground {
            identities: on.identities.clone(),
            serves: on.serves.clone(),
            clock: on.clock.clone(),
            background: on.background.clone(),
            scope: scope.child(),
        };
        let own = OwnDoor {
            identities: on.identities.clone(),
        };
        let door = Self(Arc::new(Shared {
            doorway: Arc::new(Doorway::new(own, ground)),
            pairings: on.pairings.clone(),
            state: Mutex::new(State::open(&names)),
            config: RwLock::new(tls_config(served)?),
            pin: served.trust()?.key_pin,
            workers,
            clock: on.clock.clone(),
            background: on.background.clone(),
            scope: scope.child(),
        }));
        let sweeping = door.clone();
        let sweep = move || {
            sweeping.sweep();
            std::future::ready(())
        };
        on.background
            .every("relayedDoor.sweep", scope, SWEEPS_EVERY, First::Now, sweep);
        on.pairings.relayed(names);
        Ok(door)
    }

    /// Lets go of each stream that takes too long.
    fn sweep(&self) {
        let now = self.0.clock.now_millis();
        self.0.state().sweep(now);
    }

    /// A renewed pass named other regions: phones may use these names from now on.
    pub fn rename(&self, names: Vec<String>) {
        self.0.state().names = lower(&names);
        self.0.pairings.relayed(names);
    }

    /// Serves phones the relay brings from now on a certificate made again: of the same key alone, as another would turn every
    /// paired phone away.
    pub fn use_certificate(&self, served: &Served) -> Result<(), NotListening> {
        if served.trust()?.key_pin != self.0.pin {
            return Err(NotListening::AnotherKey);
        }
        let config = tls_config(served)?;
        *self
            .0
            .config
            .write()
            .unwrap_or_else(PoisonError::into_inner) = config;
        Ok(())
    }

    /// Shuts it: what it holds is cut, and no code carries the workspace's relay names.
    pub fn close(&self) {
        {
            let mut state = self.0.state();
            state.open = false;
            while let Some(id) = state.held.keys().next().copied() {
                state.release(id);
            }
        }
        self.0.pairings.relayed(Vec::new());
    }
}

fn lower(names: &[String]) -> HashSet<String> {
    names.iter().map(|name| name.to_lowercase()).collect()
}

impl AnswersRelay for RelayedDoor {
    fn answer(&self, client: &RelayClient) -> Result<Takes, StatusCode> {
        // A workspace that takes no workers has no door for them. Asked with nothing held: it is another's to answer.
        let workers = client.door == DoorAsked::Workers;
        let takes_workers = workers && self.0.takes_workers();
        let now = self.0.clock.now_millis();
        let key = client_key(client.address);
        let mut state = self.0.state();
        if !state.open {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        if workers && !takes_workers {
            return Err(StatusCode::NOT_FOUND);
        }
        let (id, cut) = state.take(client.address, now)?;
        drop(state);
        let place = Place {
            door: self.0.clone(),
            id,
        };
        Ok(Box::new(move |stream| {
            let door = place.door.clone();
            let on = door.clone();
            on.background
                .run("a device through the relay", &on.scope, |_| async move {
                    let serving: BoxFuture<'static, ()> = if workers {
                        door.to_workers(stream, id)
                    } else {
                        Box::pin(to_api(door, stream, key, id, cut.clone()))
                    };
                    tokio::select! {
                        biased;
                        // The stream goes with what served it, which aborts it.
                        () = cut.cancelled() => {}
                        () = serving => {}
                    }
                    drop(place);
                });
        }))
    }
}

impl Shared {
    /// A worker's stream, to the worker listener as it came. Until that has checked the worker's certificate it waits as a
    /// phone's does before its device proof; after, it is held as a phone's past it.
    fn to_workers(self: &Arc<Self>, stream: RelayStream, id: u64) -> BoxFuture<'static, ()> {
        let door = self.clone();
        let verified = Box::new(move || door.state().through(id));
        match &self.workers {
            Some(workers) => workers.take(stream, verified),
            None => Box::pin(std::future::ready(())),
        }
    }

    /// Marks a stream's TLS as through, where it is by one of the workspace's names.
    fn secured(&self, name: Option<&str>, id: u64) -> Option<String> {
        let name = name?.to_lowercase();
        let name = name.strip_suffix('.').unwrap_or(&name).to_owned();
        let mut state = self.state();
        // The relay routed by this name; it is one of the workspace's, or nothing here is for it.
        if !state.open || !state.names.contains(&name) {
            return None;
        }
        state.held.get_mut(&id)?.secure = true;
        Some(name)
    }
}

/// A phone's stream: its TLS, to the workspace's own certificate, then its requests, until it closes. Once it is the API's it
/// goes on there, holding its place, until that ends or it is cut.
async fn to_api(
    door: Arc<Shared>,
    stream: RelayStream,
    client: String,
    id: u64,
    cut: CancellationToken,
) {
    let rest = stream.rest();
    let config = door
        .config
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let Ok(stream) = TlsAcceptor::from(config).accept(stream).await else {
        return;
    };
    let Some(name) = door.secured(stream.get_ref().1.server_name(), id) else {
        return;
    };
    let over = CancellationToken::new();
    let through = door.clone();
    let visitor = Arc::new(Visitor {
        client,
        name: Some(name),
        through: Some(Box::new(move || through.state().through(id))),
        place: None,
        // Its upgraded connection is served on its own: cut with the stream, and holding this until it is over.
        cut: Some(cut),
        over: Some(over.clone().drop_guard()),
    });
    requests(door.doorway.clone(), visitor.clone(), stream, REQUESTS_EACH).await;
    drop(visitor);
    over.cancelled().await;
    rest.over().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_a_phone_by_its_address_or_its_network() {
        for (address, client, network) in [
            ("203.0.113.7", "203.0.113.7", "203.0.113.7"),
            ("::ffff:203.0.113.7", "203.0.113.7", "203.0.113.7"),
            (
                "2001:db8:1:2:3:4:5:6",
                "2001:db8:1:2::/64",
                "2001:db8:1::/48",
            ),
            ("2001:db8::1", "2001:db8:0:0::/64", "2001:db8:0::/48"),
        ] {
            let address = address.parse().unwrap();
            assert_eq!(client_key(address), client);
            assert_eq!(network_key(address), network);
        }
    }
    const NOW: i64 = 1_796_115_600_000;

    fn at(address: &str) -> IpAddr {
        address.parse().unwrap()
    }

    /// Takes one from this address: its number.
    fn took(door: &mut State, address: &str) -> u64 {
        door.take(at(address), NOW).unwrap().0
    }

    fn turned(door: &mut State, address: &str) -> StatusCode {
        door.take(at(address), NOW).unwrap_err()
    }

    /// A stranger's address, eight to a /64 of one /48.
    fn strangers(nth: usize) -> String {
        format!("2001:db8:1:{}::1", nth / 8)
    }

    #[test]
    fn takes_eight_streams_from_one_address_at_once() {
        let mut door = State::open(&[]);
        let held: Vec<u64> = (0..8).map(|_| took(&mut door, "198.51.100.1")).collect();
        let too_many = StatusCode::TOO_MANY_REQUESTS;
        assert_eq!(turned(&mut door, "198.51.100.1"), too_many);
        // An IPv6 one by its network's /64, whichever address of it.
        for last in 0..8 {
            took(&mut door, &format!("2001:db8:1:2::{last}"));
        }
        assert_eq!(turned(&mut door, "2001:db8:1:2::9"), too_many);
        took(&mut door, "2001:db8:1:3::1");
        // One that closes makes way for another, but thirty a minute are all it may open.
        door.release(held[0]);
        for _ in 8..30 {
            let next = took(&mut door, "198.51.100.1");
            door.release(next);
        }
        assert_eq!(turned(&mut door, "198.51.100.1"), too_many);
        door.take(at("198.51.100.1"), NOW + MINUTE).unwrap();
    }

    #[test]
    fn makes_room_from_the_network_holding_most_and_never_from_a_phone_through_the_proof() {
        let mut door = State::open(&[]);
        let phone = took(&mut door, "203.0.113.50");
        let first = took(&mut door, &strangers(0));
        for stranger in 1..63 {
            took(&mut door, &strangers(stranger));
        }
        assert_eq!(door.held.len(), 64);
        // Full: the oldest of the strangers goes, and its stream is cut, not the phone's, though it came before.
        let cut = door.held[&first].cut.clone();
        took(&mut door, &strangers(63));
        assert!(cut.is_cancelled());
        for stranger in 64..140 {
            took(&mut door, &strangers(stranger));
        }
        let another = took(&mut door, "198.51.100.9");
        assert_eq!(door.held.len(), 64);
        assert!(door.held.contains_key(&phone) && door.held.contains_key(&another));
        // Once every stream is past the proof, a new one waits for a place.
        for id in door.held.keys().copied().collect::<Vec<_>>() {
            door.through(id);
        }
        assert_eq!(
            turned(&mut door, "192.0.2.1"),
            StatusCode::SERVICE_UNAVAILABLE
        );
        door.release(phone);
        took(&mut door, "192.0.2.1");
    }

    #[test]
    fn lets_go_of_one_whose_tls_or_proof_takes_too_long() {
        let mut door = State::open(&[]);
        let [silent, greeted, through] =
            ["198.51.100.3", "198.51.100.4", "198.51.100.5"].map(|from| took(&mut door, from));
        door.held.get_mut(&greeted).unwrap().secure = true;
        door.through(through);
        let held = |door: &State| door.held.keys().copied().collect::<Vec<_>>();
        door.sweep(NOW + 9_999);
        assert_eq!(held(&door), [silent, greeted, through]);
        door.sweep(NOW + 10_000);
        assert_eq!(held(&door), [greeted, through]);
        door.sweep(NOW + 20_000);
        assert_eq!(held(&door), [through]);
    }

    #[test]
    fn forgets_the_address_least_recently_seen_rather_than_turn_a_new_one_away() {
        let mut door = State::open(&[]);
        let staying = took(&mut door, "203.0.113.1");
        for address in 0..300 {
            let from = format!("198.51.{}.{}", 100 + address / 200, address % 200);
            let id = took(&mut door, &from);
            door.release(id);
        }
        assert_eq!(door.clients.seen.len(), 256);
        // One with a stream open is never forgotten, however long ago it was seen.
        assert!(door.clients.seen.contains_key("203.0.113.1"));
        assert!(!door.clients.seen.contains_key("198.51.100.0"));
        door.release(staying);
    }
}
