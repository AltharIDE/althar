//! How often one client may knock: sixty times a minute, from its first.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

const EVERY: i64 = 60_000;
const MOST: u32 = 60;
/// Clients remembered: past this the least recently seen is forgotten, so strangers knocking from many addresses can't keep
/// a new one out.
const REMEMBERED: usize = 256;

struct Seen {
    until: i64,
    count: u32,
    /// When it last knocked, among all of them.
    turn: u64,
}

#[derive(Default)]
struct Kept {
    seen: HashMap<String, Seen>,
    turns: u64,
}

#[derive(Default)]
pub struct Limits(Mutex<Kept>);

impl Limits {
    /// Whether a client that knocks now is heard, the knock counted.
    pub fn admits(&self, client: &str, now: i64) -> bool {
        // Each change of it is whole before the lock is let go of.
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.seen.retain(|_, seen| seen.until > now);
        kept.turns += 1;
        let turn = kept.turns;
        if !kept.seen.contains_key(client) && kept.seen.len() >= REMEMBERED {
            let oldest = kept.seen.iter().min_by_key(|(_, seen)| seen.turn);
            let oldest = oldest.map(|(client, _)| client.clone());
            kept.seen.remove(&oldest.unwrap_or_default());
        }
        let seen = kept.seen.entry(client.to_owned()).or_insert(Seen {
            until: now + EVERY,
            count: 0,
            turn,
        });
        seen.turn = turn;
        seen.count = seen.count.saturating_add(1);
        seen.count <= MOST
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_is_heard_sixty_times_a_minute() {
        let limits = Limits::default();
        let heard = (0..61).filter(|_| limits.admits("a", 5)).count();
        assert_eq!(heard, 60);
        assert!(limits.admits("b", 5));
        assert!(!limits.admits("a", EVERY + 4) && limits.admits("a", EVERY + 5));
    }

    #[test]
    fn strangers_never_keep_a_new_one_out() {
        let limits = Limits::default();
        for _ in 0..60 {
            limits.admits("mine", 0);
        }
        for stranger in 0..REMEMBERED {
            assert!(limits.admits(&stranger.to_string(), 0));
            // Seen again meanwhile, it isn't the least recently seen.
            assert!(!limits.admits("mine", 0));
        }
        assert!(limits.admits("new", 0));
    }
}
