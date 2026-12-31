//! What the cards' reads and their watcher tell each other ([`crate::cards`], [`crate::card_watcher`]): how far each card
//! was worked out here, and which a read showed otherwise: as they stood before anything of them was looked at, or between
//! two looks of the watcher's, to be looked at again after.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use althar_kit::background::Queue;

/// How long a card stands before one shown again is looked at again: git, the disk and the time move it with nothing said
/// (`KEPT_FOR`).
pub const KEPT_FOR: i64 = 10_000;

/// A card as this runtime worked it out.
#[derive(Clone)]
struct Out {
    view: Arc<str>,
    /// How far the feed was read as it was.
    to: i64,
    at: i64,
    /// Settled, it is looked at once: only a change moves it.
    settled: bool,
    turns_at: Option<i64>,
}

/// A card as reads showed it, each view once.
pub type Views = Vec<Arc<str>>;

#[derive(Default)]
struct Held {
    out: HashMap<String, Out>,
    /// Those a read showed, to be looked at, each with the views it showed.
    shown: BTreeMap<String, Views>,
}

#[derive(Default)]
pub struct Looked {
    held: Mutex<Held>,
    /// Where the feed stood as this runtime opened, and what wakes the watcher; none before it starts.
    watched: OnceLock<(i64, Queue<()>)>,
}

impl Looked {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The watcher starts, on what the feed says after `after`.
    pub fn watched(&self, after: i64, wake: Queue<()>) {
        // One watches at a time: a second would say every card twice.
        let _ = self.watched.set((after, wake));
    }

    /// Whether a change this far in the feed is since the runtime opened.
    pub fn is_since_opening(&self, cursor: i64) -> bool {
        self.watched.get().is_some_and(|(after, _)| cursor > *after)
    }

    /// Whether a view is as a card was worked out here, a change of it at `moved` read.
    pub fn stands(&self, task_id: &str, view: &str, moved: i64) -> bool {
        (self.held().out.get(task_id)).is_some_and(|out| out.to >= moved && *out.view == *view)
    }

    /// When the clock alone moves a card next, where the view is as it was worked out here.
    pub fn turns_at(&self, task_id: &str, view: &str) -> Option<i64> {
        let held = self.held();
        let out = held.out.get(task_id).filter(|out| *out.view == *view);
        out.and_then(|out| out.turns_at)
    }

    /// A card came out at `now`, the feed read to `to`; none for a task that is gone. What a read showed of it otherwise is
    /// looked at again, but for the views in `looked_at`, which this look was held to.
    pub fn worked_out(
        &self,
        task_id: &str,
        view: Option<&str>,
        looked_at: &[Arc<str>],
        (to, now): (i64, i64),
        settled: bool,
        turns_at: Option<i64>,
    ) {
        let mut held = self.held();
        if let Some(shown) = held.shown.get_mut(task_id) {
            shown.retain(|one| view.is_some_and(|view| **one != *view) && !looked_at.contains(one));
            if shown.is_empty() {
                held.shown.remove(task_id);
            }
        }
        match view {
            None => {
                held.out.remove(task_id);
            }
            Some(view) => {
                let out = Out {
                    view: view.into(),
                    to,
                    at: now,
                    settled,
                    turns_at,
                };
                held.out.insert(task_id.to_owned(), out);
            }
        }
    }

    /// A read showed a task's card so, worked out from the record alone, or a while ago, or otherwise than the watcher last
    /// had it: it is looked at again. Whoever read it is told where it comes out otherwise, though to the watcher it is as
    /// it was: a card can move and move back between two of its looks.
    pub fn shown(&self, task_id: &str, view: &str, now: i64) {
        let Some((_, wake)) = self.watched.get() else {
            return;
        };
        let mut held = self.held();
        let stands = (held.out.get(task_id))
            .is_some_and(|out| *out.view == *view && (out.settled || now - out.at < KEPT_FOR));
        if stands {
            return;
        }
        let views = held.shown.entry(task_id.to_owned()).or_default();
        if views.iter().any(|one| **one == *view) {
            return;
        }
        views.push(view.into());
        drop(held);
        wake.offer(());
    }

    /// What reads showed of a card since it was last looked at.
    pub fn shown_of(&self, task_id: &str) -> Views {
        self.held().shown.get(task_id).cloned().unwrap_or_default()
    }

    /// Up to `most` of those shown, to look at now, and whether more are left.
    pub fn to_look_at(&self, most: usize) -> (Vec<String>, bool) {
        let held = self.held();
        let first = held.shown.iter().take(most);
        let first = first.map(|(id, _)| id.clone()).collect();
        (first, held.shown.len() > most)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_shown_is_looked_at_once_until_it_is_old() {
        let looked = Looked::default();
        looked.shown("task_a", "[]", 0);
        assert!(looked.to_look_at(1).0.is_empty(), "nobody watches yet");
        looked.watched(7, Queue::unbounded());
        assert!(looked.is_since_opening(8) && !looked.is_since_opening(7));
        looked.shown("task_a", "[1]", 0);
        looked.shown("task_b", "[2]", 0);
        let (first, more) = looked.to_look_at(1);
        assert_eq!((first.len(), more), (1, true));
        looked.worked_out(
            "task_a",
            Some("[3]"),
            &["[1]".into()],
            (9, 100),
            false,
            Some(500),
        );
        looked.worked_out("task_b", Some("[2]"), &[], (9, 100), true, None);
        assert!(looked.stands("task_a", "[3]", 9));
        assert_eq!(looked.turns_at("task_a", "[3]"), Some(500));
        assert_eq!(looked.turns_at("task_a", "[1]"), None);
        assert!(!looked.stands("task_a", "[3]", 10), "it moved since");
        assert!(
            !looked.stands("task_a", "[1]", 9),
            "a read of before it was written"
        );
        looked.shown("task_a", "[3]", 200);
        looked.shown("task_b", "[2]", 100_000);
        assert!(looked.to_look_at(4).0.is_empty());
        looked.shown("task_a", "[3]", 100 + KEPT_FOR);
        assert_eq!(looked.to_look_at(4).0.len(), 1);
    }

    #[test]
    fn what_a_read_showed_while_a_card_was_looked_at_is_left_to_the_next_look() {
        let looked = Looked::default();
        looked.watched(7, Queue::unbounded());
        looked.worked_out("task_a", Some("[1]"), &[], (8, 0), false, None);
        looked.shown("task_a", "[2]", 1);
        let held_to = looked.shown_of("task_a");
        assert_eq!(held_to, ["[2]".into()]);
        looked.shown("task_a", "[3]", 1);
        looked.worked_out("task_a", Some("[1]"), &held_to, (9, 1), false, None);
        assert_eq!(looked.shown_of("task_a"), ["[3]".into()]);
        looked.worked_out("task_a", Some("[3]"), &[], (10, 1), false, None);
        assert!(looked.shown_of("task_a").is_empty());
    }
}
