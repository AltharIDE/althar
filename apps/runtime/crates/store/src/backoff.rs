//! What failed and waits a while before it is tried again (`backoff`, packages/runtime/src/store/instance/failures.ts), each
//! by its own key, so one that can't go on never holds up the rest.

use std::collections::HashMap;

/// How long after it first fails something is tried again, in milliseconds: twice as long after each time it fails again, up
/// to [`MOST`].
const FIRST: i64 = 10_000;

const MOST: i64 = 600_000;

#[derive(Debug, Default)]
pub struct Backoff(HashMap<String, (u32, i64)>);

impl Backoff {
    /// When something may be tried, in milliseconds: 0 for what hasn't failed.
    pub fn not_before(&self, key: &str) -> i64 {
        self.0.get(key).map_or(0, |(_, until)| *until)
    }

    pub fn failed(&mut self, key: &str, now: i64) {
        let (times, until) = self.0.entry(key.to_owned()).or_default();
        *until = now + (FIRST << (*times).min(6)).min(MOST);
        *times += 1;
    }

    pub fn passed(&mut self, key: &str) {
        self.0.remove(key);
    }

    /// It didn't fail, but can't go on before `until`.
    pub fn rests(&mut self, key: &str, until: i64) {
        self.0.insert(key.to_owned(), (0, until));
    }

    /// Forgets what is no longer tried.
    pub fn keeps(&mut self, still: impl Fn(&str) -> bool) {
        self.0.retain(|key, _| still(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_twice_as_long_each_time_up_to_ten_minutes() {
        let mut tried = Backoff::default();
        assert_eq!(tried.not_before("one"), 0);
        let mut waited = Vec::new();
        for _ in 0..9 {
            tried.failed("one", 1_000);
            waited.push((tried.not_before("one") - 1_000) / 1_000);
        }
        assert_eq!(waited, [10, 20, 40, 80, 160, 320, 600, 600, 600]);
        tried.passed("one");
        assert_eq!(tried.not_before("one"), 0);
        tried.rests("two", 5);
        tried.failed("two", 0);
        assert_eq!(tried.not_before("two"), 10_000);
        tried.keeps(|key| key == "one");
        assert_eq!(tried.not_before("two"), 0);
    }
}
