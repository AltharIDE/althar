//! Which node holds a home's link (PROTOCOL.md §3.8 and §7): this node's own links, what peers announced, and the
//! answers of look-ups at the peers, kept 10 seconds.
//!
//! One link per home: of two, the one with the later `(epoch, link)` wins, here and on every peer. A node's epochs
//! only go forward, even if its clock steps back, so its own newer link always wins over its own older one.
//! Announcements come from authenticated peers, but are bounded anyway; look-up answers are keyed by names
//! strangers send, so they are bounded and expire.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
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

/// What registering a link found.
#[derive(Debug, Default)]
pub struct Registered {
    /// This node's older link for the home, which the new one displaces.
    pub displaced: Option<Arc<LinkHandle>>,
    /// A newer link for the home that a peer already announced, which displaces the new one.
    pub superseded_by: Option<Holder>,
}

#[derive(Debug)]
struct Answer {
    holder: Option<Holder>,
    at: Instant,
}

/// The node's map of homes to links.
#[derive(Debug)]
pub struct Router {
    own: Mutex<HashMap<HomeId, Arc<LinkHandle>>>,
    announced: Mutex<HashMap<HomeId, Holder>>,
    answers: Mutex<HashMap<HomeId, Answer>>,
    last_epoch: Mutex<i64>,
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
            own: Mutex::new(HashMap::new()),
            announced: Mutex::new(HashMap::new()),
            answers: Mutex::new(HashMap::new()),
            last_epoch: Mutex::new(i64::MIN),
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

    /// Records a link that authenticated here.
    pub fn register(&self, link: Arc<LinkHandle>) -> Registered {
        let mut registered = Registered::default();
        if let Some(holder) = lock(&self.announced).get(&link.home)
            && holder.newer_than(link.epoch, &link.id)
        {
            registered.superseded_by = Some(holder.clone());
        }
        lock(&self.answers).remove(&link.home);
        let mut own = lock(&self.own);
        let current = own.get(&link.home).cloned();
        match current {
            Some(current)
                if (current.epoch, current.id.as_str()) > (link.epoch, link.id.as_str()) =>
            {
                // Two links for one home whose handshakes finished out of order: the later epoch stays.
                registered.superseded_by = Some(current.holder(&self.node));
            }
            _ => {
                registered.displaced = own.insert(link.home, link);
            }
        }
        registered
    }

    /// Forgets a link that closed, unless a newer one for its home has taken its place.
    pub fn unregister(&self, home: &HomeId, link: &str) {
        let mut own = lock(&self.own);
        if own.get(home).is_some_and(|held| held.id == link) {
            own.remove(home);
        }
    }

    /// Records a peer's announcement. Returns this node's link for the home if the announced one is newer, which
    /// it no longer routes to and which the caller displaces.
    pub fn announced(&self, home: HomeId, holder: Holder) -> Option<Arc<LinkHandle>> {
        lock(&self.answers).remove(&home);
        let displaced = {
            let mut own = lock(&self.own);
            match own.get(&home) {
                Some(link) if holder.newer_than(link.epoch, &link.id) => own.remove(&home),
                _ => None,
            }
        };
        let mut announced = lock(&self.announced);
        let newer = announced
            .get(&home)
            .is_none_or(|known| holder.newer_than(known.epoch, &known.link));
        if newer && (announced.len() < MAX_ANNOUNCED || announced.contains_key(&home)) {
            announced.insert(home, holder);
        }
        displaced
    }

    /// Forgets what `node` announced, when the connection it announced on is gone.
    pub fn forget_node(&self, node: &str) {
        lock(&self.announced).retain(|_, holder| holder.node != node);
        lock(&self.answers).retain(|_, answer| {
            answer
                .holder
                .as_ref()
                .is_none_or(|holder| holder.node != node)
        });
    }

    /// Forgets that `node` holds `home`, when it said it doesn't.
    pub fn forget(&self, home: &HomeId, node: &str) {
        let mut announced = lock(&self.announced);
        if announced
            .get(home)
            .is_some_and(|holder| holder.node == node)
        {
            announced.remove(home);
        }
        lock(&self.answers).remove(home);
    }

    /// Where `home` can be reached, from what this node knows.
    pub fn find(&self, home: &HomeId, now: Instant) -> Known {
        if let Some(link) = lock(&self.own).get(home) {
            return Known::Here(link.clone());
        }
        if let Some(holder) = lock(&self.announced).get(home) {
            return Known::At(holder.clone());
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
        lock(&self.own).get(home).cloned()
    }

    /// Every link held here.
    pub fn links(&self) -> Vec<Arc<LinkHandle>> {
        lock(&self.own).values().cloned().collect()
    }

    /// How many links are held here.
    pub fn count(&self) -> usize {
        lock(&self.own).len()
    }

    /// How many announcements and answers are kept, for metrics.
    pub fn sizes(&self) -> (usize, usize) {
        (lock(&self.announced).len(), lock(&self.answers).len())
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
        assert!(router.register(first.clone()).displaced.is_none());
        let registered = router.register(second.clone());
        assert!(registered.displaced.is_some_and(|old| old.id == "lnk_a"));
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
    fn a_newer_announcement_displaces_the_local_link_and_an_older_one_does_not() {
        let router = Router::new("eu-2", Duration::from_secs(10));
        let link = handle(home(2), "lnk_m", 5000);
        router.register(link);
        assert!(
            router
                .announced(home(2), holder("eu-1", "lnk_a", 4000))
                .is_none()
        );
        assert!(matches!(
            router.find(&home(2), Instant::now()),
            Known::Here(_)
        ));
        // Same epoch: the greater link id wins.
        let displaced = router.announced(home(2), holder("eu-1", "lnk_z", 5000));
        assert!(displaced.is_some_and(|old| old.id == "lnk_m"));
        let found = router.find(&home(2), Instant::now());
        assert!(
            matches!(found, Known::At(ref at) if at.node == "eu-1"),
            "{found:?}"
        );
        // An older announcement doesn't replace a newer one.
        router.announced(home(2), holder("eu-3", "lnk_q", 4500));
        assert!(
            matches!(router.find(&home(2), Instant::now()), Known::At(at) if at.node == "eu-1")
        );
        // A link registering here after a newer one was announced elsewhere loses to it.
        let late = handle(home(2), "lnk_c", 4999);
        assert!(router.register(late).superseded_by.is_some());
        router.forget_node("eu-1");
        assert!(matches!(
            router.find(&home(2), Instant::now()),
            Known::Here(_)
        ));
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
        router.announced(home(5), holder("eu-2", "lnk_b", 2));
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
