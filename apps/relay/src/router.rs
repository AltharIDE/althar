//! Which node holds a home's link (PROTOCOL.md §3.8 and §7): this node's own links, what peers announced, and the
//! answers of look-ups at the peers, kept 10 seconds.
//!
//! One link per home: of two, the one with the later `(epoch, link)` wins, here and on every peer. A node's epochs
//! only go forward, even if its clock steps back, so its own newer link always wins over its own older one.
//! Announcements come from authenticated peers, but are bounded anyway; look-up answers are keyed by names
//! strangers send, so they are bounded and expire.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use crate::{link::LinkHandle, names::HomeId};

/// The most announcements kept: far more homes than a region's nodes hold links for.
const MAX_ANNOUNCED: usize = 1_000_000;
/// The most look-up answers kept.
const MAX_ANSWERS: usize = 65_536;

/// Who holds a home's link, as nodes tell each other (`{node, link, epoch}`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holder {
    /// The node.
    pub node: String,
    /// The link's id.
    pub link: String,
    /// When the link authenticated, in Unix milliseconds by its node's clock.
    pub epoch: i64,
}

impl Holder {
    /// Whether this link is newer than the one at `epoch` with id `link`: later, or as late with the greater id.
    pub fn newer_than(&self, epoch: i64, link: &str) -> bool {
        (self.epoch, self.link.as_str()) > (epoch, link)
    }
}

/// Where a home can be reached, as far as this node knows without asking.
#[derive(Debug)]
pub enum Known {
    /// On a link here.
    Here(Arc<LinkHandle>),
    /// On a peer.
    At(Holder),
    /// Nowhere: the peers were asked a moment ago.
    Nowhere,
    /// Nothing known: ask the peers.
    Unknown,
}

/// What registering a link came to.
#[derive(Debug)]
pub enum Registration {
    /// It holds the home here now; this node's older link for the home, if any, is out of the routes and is the
    /// caller's to displace.
    Registered {
        /// The older link.
        displaced: Option<Arc<LinkHandle>>,
    },
    /// A newer link for the home already holds it, here or on a peer: this one was not registered, and is the
    /// caller's to tell `displaced` and close.
    Superseded(Holder),
}

#[derive(Debug)]
struct Answer {
    holder: Option<Holder>,
    at: Instant,
}

/// A peer's claim to a home, and the connection it came on.
#[derive(Debug)]
struct Claim {
    holder: Holder,
    connection: u64,
}

/// This node's links and its peers' claims, under one lock so a link and a claim are always weighed against each
/// other at once.
#[derive(Debug, Default)]
struct Homes {
    own: HashMap<HomeId, Arc<LinkHandle>>,
    announced: HashMap<HomeId, Claim>,
    /// Links that were welcomed and haven't registered yet, each holding a place under `max_links`.
    reserved: usize,
}

/// A link's place under `max_links`, taken at its hello and given back if it never registers.
#[derive(Debug)]
pub struct Slot {
    homes: Arc<Mutex<Homes>>,
    counted: bool,
}

impl Slot {
    /// Gives the place back, inside a lock already held.
    fn release(&mut self, homes: &mut Homes) {
        if self.counted {
            self.counted = false;
            homes.reserved = homes.reserved.saturating_sub(1);
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if self.counted {
            let homes = self.homes.clone();
            self.release(&mut lock(&homes));
        }
    }
}

/// The node's map of homes to links.
#[derive(Debug)]
pub struct Router {
    homes: Arc<Mutex<Homes>>,
    answers: Mutex<HashMap<HomeId, Answer>>,
    last_epoch: Mutex<i64>,
    connections: AtomicU64,
    node: String,
    answers_last: Duration,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // Every critical section here is a few map operations; a panic in one can't leave a map half-changed.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Router {
    /// An empty router for the node called `node`, whose look-up answers last `answers_last`.
    pub fn new(node: &str, answers_last: Duration) -> Self {
        Self {
            homes: Arc::new(Mutex::new(Homes::default())),
            answers: Mutex::new(HashMap::new()),
            last_epoch: Mutex::new(i64::MIN),
            connections: AtomicU64::new(0),
            answers_last,
            node: node.to_owned(),
        }
    }

    /// The epoch for a link authenticating now: the clock's milliseconds, or one past the last epoch if the clock
    /// hasn't moved on.
    pub fn next_epoch(&self, now_millis: i64) -> i64 {
        let mut last = lock(&self.last_epoch);
        *last = now_millis.max(last.saturating_add(1));
        *last
    }

    /// Takes a place for a link to `home` at its hello, unless `max_links` are held or promised. A home that has a
    /// link here already gets one free: its new link takes the old one's place.
    pub fn reserve(&self, home: &HomeId, max_links: usize) -> Option<Slot> {
        let mut homes = lock(&self.homes);
        let counted = !homes.own.contains_key(home);
        if counted {
            if homes.own.len() + homes.reserved >= max_links {
                return None;
            }
            homes.reserved += 1;
        }
        Some(Slot {
            homes: self.homes.clone(),
            counted,
        })
    }

    /// Records a link that authenticated here, in its reserved place, unless a newer link for its home already
    /// holds it here or on a peer. Decided under one lock, so no claim can arrive between the weighing and the
    /// recording.
    pub fn register(&self, link: Arc<LinkHandle>, mut slot: Slot) -> Registration {
        let registration = {
            let mut homes = lock(&self.homes);
            slot.release(&mut homes);
            let claimed = homes
                .announced
                .get(&link.home)
                .filter(|claim| claim.holder.newer_than(link.epoch, &link.id))
                .map(|claim| claim.holder.clone());
            let newer_here = homes
                .own
                .get(&link.home)
                .filter(|current| {
                    (current.epoch, current.id.as_str()) > (link.epoch, link.id.as_str())
                })
                .map(|current| current.holder(&self.node));
            match claimed.or(newer_here) {
                Some(newer) => Registration::Superseded(newer),
                None => Registration::Registered {
                    displaced: homes.own.insert(link.home, link.clone()),
                },
            }
        };
        if matches!(registration, Registration::Registered { .. }) {
            lock(&self.answers).remove(&link.home);
        }
        registration
    }

    /// Forgets a link that closed, unless a newer one for its home has taken its place.
    pub fn unregister(&self, home: &HomeId, link: &str) {
        let mut homes = lock(&self.homes);
        if homes.own.get(home).is_some_and(|held| held.id == link) {
            homes.own.remove(home);
        }
    }

    /// A number for a peer's connection, which what it announces is kept under.
    pub fn next_connection(&self) -> u64 {
        self.connections.fetch_add(1, Ordering::Relaxed)
    }

    /// Records a peer's announcement, made on its connection `connection`. A link announced again, as a peer does
    /// when its connection comes back, is kept under the newer connection. Returns this node's link for the home
    /// if the announced one is newer, which it no longer routes to and which the caller displaces.
    pub fn announced(
        &self,
        home: HomeId,
        holder: Holder,
        connection: u64,
    ) -> Option<Arc<LinkHandle>> {
        lock(&self.answers).remove(&home);
        let mut homes = lock(&self.homes);
        let displaced = match homes.own.get(&home) {
            Some(link) if holder.newer_than(link.epoch, &link.id) => homes.own.remove(&home),
            _ => None,
        };
        let newer = homes.announced.get(&home).is_none_or(|known| {
            known.holder == holder || holder.newer_than(known.holder.epoch, &known.holder.link)
        });
        if newer && (homes.announced.len() < MAX_ANNOUNCED || homes.announced.contains_key(&home)) {
            homes.announced.insert(home, Claim { holder, connection });
        }
        displaced
    }

    /// Forgets what was announced on `connection`, when that connection is gone. Claims a peer made on another of
    /// its connections stand.
    pub fn forget_connection(&self, connection: u64) {
        lock(&self.homes)
            .announced
            .retain(|_, claim| claim.connection != connection);
    }

    /// Forgets that `node` holds `home`, when it said it doesn't.
    pub fn forget(&self, home: &HomeId, node: &str) {
        {
            let mut homes = lock(&self.homes);
            if homes
                .announced
                .get(home)
                .is_some_and(|claim| claim.holder.node == node)
            {
                homes.announced.remove(home);
            }
        }
        lock(&self.answers).remove(home);
    }

    /// Where `home` can be reached, from what this node knows.
    pub fn find(&self, home: &HomeId, now: Instant) -> Known {
        {
            let homes = lock(&self.homes);
            if let Some(link) = homes.own.get(home) {
                return Known::Here(link.clone());
            }
            if let Some(claim) = homes.announced.get(home) {
                return Known::At(claim.holder.clone());
            }
        }
        let mut answers = lock(&self.answers);
        match answers.get(home) {
            Some(answer) if now.saturating_duration_since(answer.at) < self.answers_last => {
                match &answer.holder {
                    Some(holder) => Known::At(holder.clone()),
                    None => Known::Nowhere,
                }
            }
            Some(_) => {
                answers.remove(home);
                Known::Unknown
            }
            None => Known::Unknown,
        }
    }

    /// Keeps the peers' answer about `home` for a while. When full, expired answers make room; if none have, the
    /// answer isn't kept.
    pub fn remember(&self, home: HomeId, holder: Option<Holder>, now: Instant) {
        let mut answers = lock(&self.answers);
        if answers.len() >= MAX_ANSWERS && !answers.contains_key(&home) {
            let last = self.answers_last;
            answers.retain(|_, answer| now.saturating_duration_since(answer.at) < last);
            if answers.len() >= MAX_ANSWERS {
                return;
            }
        }
        answers.insert(home, Answer { holder, at: now });
    }

    /// This node's link for `home`.
    pub fn local(&self, home: &HomeId) -> Option<Arc<LinkHandle>> {
        lock(&self.homes).own.get(home).cloned()
    }

    /// Every link held here.
    pub fn links(&self) -> Vec<Arc<LinkHandle>> {
        lock(&self.homes).own.values().cloned().collect()
    }

    /// How many links are held here.
    pub fn count(&self) -> usize {
        lock(&self.homes).own.len()
    }

    /// How many links are held here or promised a place.
    pub fn held_and_reserved(&self) -> usize {
        let homes = lock(&self.homes);
        homes.own.len() + homes.reserved
    }

    /// How many announcements and answers are kept, for metrics.
    pub fn sizes(&self) -> (usize, usize) {
        let announced = lock(&self.homes).announced.len();
        (announced, lock(&self.answers).len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::tests::handle;

    fn home(byte: u8) -> HomeId {
        HomeId::from_hex(&format!("{byte:02x}").repeat(16)).unwrap_or_else(|| panic!("an id"))
    }

    fn holder(node: &str, link: &str, epoch: i64) -> Holder {
        Holder {
            node: node.into(),
            link: link.into(),
            epoch,
        }
    }

    /// Registers `link` in a place reserved for it, as a link that was welcomed does.
    fn register(router: &Router, link: Arc<LinkHandle>) -> Registration {
        let Some(slot) = router.reserve(&link.home, usize::MAX) else {
            panic!("a place");
        };
        router.register(link, slot)
    }

    fn displaced(registration: Registration) -> Option<Arc<LinkHandle>> {
        match registration {
            Registration::Registered { displaced } => displaced,
            Registration::Superseded(newer) => panic!("superseded by {newer:?}"),
        }
    }

    #[test]
    fn epochs_only_go_forward() {
        let router = Router::new("eu-2", Duration::from_secs(10));
        assert_eq!(router.next_epoch(1000), 1000);
        assert_eq!(router.next_epoch(1000), 1001);
        assert_eq!(router.next_epoch(900), 1002);
        assert_eq!(router.next_epoch(5000), 5000);
    }

    #[test]
    fn the_newest_link_wins_and_the_older_is_handed_back() {
        let router = Router::new("eu-2", Duration::from_secs(10));
        let first = handle(home(1), "lnk_a", 1000);
        let second = handle(home(1), "lnk_b", 2000);
        assert!(displaced(register(&router, first.clone())).is_none());
        let older = displaced(register(&router, second.clone()));
        assert!(older.is_some_and(|old| old.id == "lnk_a"));
        assert!(
            router
                .local(&home(1))
                .is_some_and(|link| link.id == "lnk_b")
        );
        // The older link closing doesn't take the newer one's place away.
        router.unregister(&home(1), "lnk_a");
        assert_eq!(router.count(), 1);
        router.unregister(&home(1), "lnk_b");
        assert_eq!(router.count(), 0);
    }

    #[test]
    fn an_older_link_finishing_last_is_not_registered_over_the_newer() {
        // Two hellos for one home, the earlier one's control stream opening last: it must not take the home, nor
        // linger unrouted beside it.
        let router = Router::new("eu-2", Duration::from_secs(10));
        let newer = handle(home(1), "lnk_b", 2000);
        let older = handle(home(1), "lnk_a", 1000);
        assert!(displaced(register(&router, newer)).is_none());
        let registration = register(&router, older);
        assert!(
            matches!(&registration, Registration::Superseded(by) if by.link == "lnk_b" && by.node == "eu-2" && by.epoch == 2000),
            "{registration:?}"
        );
        assert!(
            router
                .local(&home(1))
                .is_some_and(|link| link.id == "lnk_b")
        );
        assert_eq!(router.count(), 1);
        assert_eq!(router.held_and_reserved(), 1);
    }

    #[test]
    fn a_newer_announcement_displaces_the_local_link_and_an_older_one_does_not() {
        let router = Router::new("eu-2", Duration::from_secs(10));
        let link = handle(home(2), "lnk_m", 5000);
        displaced(register(&router, link));
        assert!(
            router
                .announced(home(2), holder("eu-1", "lnk_a", 4000), 1)
                .is_none()
        );
        assert!(matches!(
            router.find(&home(2), Instant::now()),
            Known::Here(_)
        ));
        // Same epoch: the greater link id wins.
        let older = router.announced(home(2), holder("eu-1", "lnk_z", 5000), 1);
        assert!(older.is_some_and(|old| old.id == "lnk_m"));
        let found = router.find(&home(2), Instant::now());
        assert!(
            matches!(found, Known::At(ref at) if at.node == "eu-1"),
            "{found:?}"
        );
        // An older announcement doesn't replace a newer one.
        router.announced(home(2), holder("eu-3", "lnk_q", 4500), 2);
        assert!(
            matches!(router.find(&home(2), Instant::now()), Known::At(at) if at.node == "eu-1")
        );
        // A link registering here after a newer one was announced elsewhere loses to it, and isn't routed to.
        let late = handle(home(2), "lnk_c", 4999);
        let registration = register(&router, late);
        assert!(
            matches!(&registration, Registration::Superseded(by) if by.link == "lnk_z" && by.node == "eu-1"),
            "{registration:?}"
        );
        assert!(router.local(&home(2)).is_none());
        assert!(
            matches!(router.find(&home(2), Instant::now()), Known::At(at) if at.link == "lnk_z")
        );
        assert_eq!(router.count(), 0);
    }

    #[test]
    fn a_peers_claims_last_as_long_as_the_connection_they_came_on() {
        let router = Router::new("eu-2", Duration::from_secs(10));
        let (old, live) = (router.next_connection(), router.next_connection());
        assert_ne!(old, live);
        router.announced(home(1), holder("eu-1", "lnk_a", 10), live);
        router.announced(home(2), holder("eu-1", "lnk_b", 10), old);
        router.announced(home(3), holder("eu-1", "lnk_c", 10), old);
        // Announced again when eu-1 caught this node up on its new connection.
        router.announced(home(3), holder("eu-1", "lnk_c", 10), live);
        // eu-1's stale connection closing doesn't take what it announced on its live one.
        router.forget_connection(old);
        assert!(matches!(
            router.find(&home(1), Instant::now()),
            Known::At(_)
        ));
        assert!(matches!(
            router.find(&home(2), Instant::now()),
            Known::Unknown
        ));
        assert!(matches!(
            router.find(&home(3), Instant::now()),
            Known::At(_)
        ));
        router.forget_connection(live);
        assert!(matches!(
            router.find(&home(1), Instant::now()),
            Known::Unknown
        ));
    }

    #[test]
    fn places_are_held_from_the_hello_until_registered_or_given_up() {
        let router = Router::new("eu-2", Duration::from_secs(10));
        let first = router.reserve(&home(1), 2);
        let second = router.reserve(&home(2), 2);
        assert!(first.is_some() && second.is_some());
        // Two hellos welcomed and not yet registered fill a node of two.
        assert!(router.reserve(&home(3), 2).is_none());
        drop(second);
        let Some(third) = router.reserve(&home(3), 2) else {
            panic!("a place given back is taken again");
        };
        let Some(first) = first else {
            panic!("a place");
        };
        displaced(router.register(handle(home(1), "lnk_a", 1), first));
        assert_eq!(router.held_and_reserved(), 2);
        // A home with a link here gets a place for its next link free: it replaces the old.
        assert!(router.reserve(&home(1), 2).is_some());
        assert!(router.reserve(&home(4), 2).is_none());
        drop(third);
        assert_eq!(router.held_and_reserved(), 1);
        // A link that is superseded gives its place back too.
        let Some(slot) = router.reserve(&home(1), 2) else {
            panic!("a place");
        };
        assert!(matches!(
            router.register(handle(home(1), "lnk_0", 0), slot),
            Registration::Superseded(_)
        ));
        assert_eq!(router.held_and_reserved(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_peers_answers_for_a_while() {
        let router = Router::new("eu-2", Duration::from_secs(10));
        let start = Instant::now();
        assert!(matches!(router.find(&home(3), start), Known::Unknown));
        router.remember(home(3), None, start);
        assert!(matches!(
            router.find(&home(3), start + Duration::from_secs(9)),
            Known::Nowhere
        ));
        assert!(matches!(
            router.find(&home(3), start + Duration::from_secs(10)),
            Known::Unknown
        ));
        router.remember(home(4), Some(holder("eu-1", "lnk_a", 1)), start);
        assert!(matches!(router.find(&home(4), start), Known::At(_)));
        router.forget(&home(4), "eu-1");
        assert!(matches!(router.find(&home(4), start), Known::Unknown));
        // An announcement replaces a "nowhere" answer at once.
        router.remember(home(5), None, start);
        router.announced(home(5), holder("eu-2", "lnk_b", 2), 0);
        assert!(matches!(router.find(&home(5), start), Known::At(_)));
        assert_eq!(router.sizes(), (1, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn holds_a_bounded_number_of_answers() {
        let router = Router::new("eu-2", Duration::from_secs(10));
        let start = Instant::now();
        for index in 0..MAX_ANSWERS + 10 {
            let mut bytes = [0u8; 16];
            bytes[..8].copy_from_slice(&(index as u64).to_le_bytes());
            let id = HomeId::from_hex(&crate::keys::hex(&bytes)).unwrap_or_else(|| panic!("an id"));
            router.remember(id, None, start);
        }
        assert_eq!(router.sizes().1, MAX_ANSWERS);
        // Once they expire, they make room.
        router.remember(home(9), None, start + Duration::from_secs(11));
        assert_eq!(router.sizes().1, 1);
    }
}
