//! What was worked out lately, kept to be used again: as much as is used, and never more than so many.

use std::{borrow::Borrow, collections::HashMap, hash::Hash, mem};

/// Two halves: once the newer is full it takes the older's place, and what of that wasn't used since goes. What is on show is
/// used at every draw, so it stays, where a whole one emptied at its limit had all of it worked out again in one frame.
pub(super) struct Lately<K, V> {
    newer: HashMap<K, V>,
    older: HashMap<K, V>,
    /// How many either half holds.
    half: usize,
}

impl<K: Eq + Hash, V: Clone> Lately<K, V> {
    pub(super) fn new(most: usize) -> Lately<K, V> {
        Lately {
            newer: HashMap::new(),
            older: HashMap::new(),
            half: most / 2,
        }
    }

    /// What is kept for `key`, used now.
    pub(super) fn used<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        if let Some(value) = self.newer.get(key) {
            return Some(value.clone());
        }
        let (key, value) = self.older.remove_entry(key)?;
        self.keep(key, value.clone());
        Some(value)
    }

    pub(super) fn keep(&mut self, key: K, value: V) {
        if self.newer.len() >= self.half {
            self.older = mem::take(&mut self.newer);
        }
        self.newer.insert(key, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_used_stays_and_the_rest_goes() {
        let mut lately = Lately::new(8);
        lately.keep("on show", 0);
        for one in 0..100 {
            lately.keep(
                ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"][one % 10],
                one,
            );
            assert_eq!(lately.used("on show"), Some(0));
            assert!(lately.newer.len() <= 4 && lately.older.len() <= 4);
        }
        lately.keep("left", 1);
        for one in ["k", "l", "m", "n", "o", "p", "q", "r"] {
            lately.keep(one, 2);
        }
        assert_eq!((lately.used("left"), lately.used("on show")), (None, None));
    }
}
