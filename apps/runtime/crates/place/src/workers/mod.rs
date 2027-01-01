//! What a project's work needs of the workspace's workers: the tools its files name ([`needs`]), and its code, which a worker fetches
//! from its host itself ([`fetching`]). Each is read behind the lists that show it, never on their way ([`KeptBehind`]).

pub mod back;
pub mod choice;
pub mod fetching;
pub mod needs;
pub mod opening;
pub mod snapshots;
pub mod tells;
pub mod waiting;

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::{Background, Scope};

/// What was last found, by what it was found of, asked again behind whoever reads it once it is old: at once what is kept, and
/// nothing the first time. One asking at a time for each, however many read meanwhile, and a later reader has what it found.
pub struct KeptBehind<K, V>(Arc<Shared<K, V>>);

struct Shared<K, V> {
    /// What the asking is called.
    name: &'static str,
    /// How long what was found stands, in milliseconds.
    stands: fn(&V) -> i64,
    background: Background,
    scope: Scope,
    kept: Mutex<Kept<K, V>>,
}

struct Kept<K, V> {
    found: HashMap<K, (i64, V)>,
    asking: HashSet<K>,
}

impl<K, V> Shared<K, V> {
    fn kept(&self) -> MutexGuard<'_, Kept<K, V>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One asking, over as it is dropped, whatever became of it.
struct Asking<K: Eq + Hash, V> {
    of: K,
    shared: Arc<Shared<K, V>>,
}

impl<K: Eq + Hash, V> Drop for Asking<K, V> {
    fn drop(&mut self) {
        self.shared.kept().asking.remove(&self.of);
    }
}

impl<K, V> KeptBehind<K, V>
where
    K: Clone + Eq + Hash + Send + 'static,
    V: Clone + Send + 'static,
{
    pub fn new(
        name: &'static str,
        stands: fn(&V) -> i64,
        background: Background,
        scope: Scope,
    ) -> Self {
        let kept = Kept {
            found: HashMap::new(),
            asking: HashSet::new(),
        };
        Self(Arc::new(Shared {
            name,
            stands,
            background,
            scope,
            kept: Mutex::new(kept),
        }))
    }

    /// What was last found of one; `ask` finds it again, behind, where nothing was or what was is old.
    pub fn of<F>(&self, one: K, ask: impl FnOnce() -> F) -> Option<V>
    where
        F: Future<Output = V> + Send + 'static,
    {
        let shared = &self.0;
        let now = shared.background.clock().now_millis();
        let (was, asks) = {
            let mut kept = shared.kept();
            let was = kept.found.get(&one).cloned();
            let is_old = |(at, found): &(i64, V)| now - at >= (shared.stands)(found);
            let asks = was.as_ref().is_none_or(is_old) && kept.asking.insert(one.clone());
            (was, asks)
        };
        if asks {
            let asking = Asking {
                of: one,
                shared: shared.clone(),
            };
            let asked = ask();
            shared
                .background
                .fork(shared.name, &shared.scope, async move {
                    let found = asked.await;
                    let shared = &asking.shared;
                    let at = shared.background.clock().now_millis();
                    shared.kept().found.insert(asking.of.clone(), (at, found));
                });
        }
        was.map(|(_, found)| found)
    }
}
