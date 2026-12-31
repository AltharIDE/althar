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
    /// How far the feed was read where the card was last said: whoever read it from before that hears it.
    said: i64,
}

/// A card as reads showed it, each view once, with how far the feed was where it was last shown so.
pub type Views = Vec<(Arc<str>, i64)>;

/// A card as the watcher found it.
pub struct Look<'a> {
    /// None for a task that is gone.
    pub view: Option<&'a str>,
    /// The views of `shown_of` it was held to.
    pub held_to: &'a [(Arc<str>, i64)],
    /// How far the feed was read as it was.
    pub to: i64,
    pub now: i64,
    pub said: bool,
    pub settled: bool,
    pub turns_at: Option<i64>,
}

#[derive(Default)]
struct Held {
    out: HashMap<String, Out>,
    /// Those a read showed, to be looked at, each with the views a window was shown: none where only the runtime read it.
    shown: BTreeMap<String, Views>,
}

impl Held {
    /// Whether a card read so, the feed at `at` then, needs no other look: it was worked out so a moment ago, or was said
    /// since.
    fn is_known(&self, task_id: &str, view: &str, (at, now): (i64, i64)) -> bool {
        self.out.get(task_id).is_some_and(|out| {
            if *out.view == *view {
                out.settled || now - out.at < KEPT_FOR
            } else {
                at <= out.said
            }
        })
    }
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

    /// A card came out so. What a read showed of it otherwise is looked at again, but for what this look was held to and what
    /// was read before the card was said: that reader hears it.
    pub fn worked_out(&self, task_id: &str, look: Look) {
        let mut held = self.held();
        let before = held.out.get(task_id).map(|out| out.said);
        let said = if look.said { Some(look.to) } else { before }.unwrap_or(-1);
        if let Some(shown) = held.shown.get_mut(task_id) {
            let is_so = |one: &str| look.view.is_none_or(|view| view == one);
            shown.retain(|one| !is_so(&one.0) && one.1 > said && !look.held_to.contains(one));
            if shown.is_empty() {
                held.shown.remove(task_id);
            }
        }
        match look.view {
            None => {
                held.out.remove(task_id);
            }
            Some(view) => {
                let out = Out {
                    view: view.into(),
                    to: look.to,
                    at: look.now,
                    settled: look.settled,
                    turns_at: look.turns_at,
                    said,
                };
                held.out.insert(task_id.to_owned(), out);
            }
        }
    }

    /// A read showed a task's card so, worked out from the record alone, or a while ago, or otherwise than the watcher last
    /// had it: it is looked at again. Whoever read it is told where it comes out otherwise, though to the watcher it is as
    /// it was: a card can move and move back between two of its looks. `at`, how far the feed was as it was read.
    pub fn shown(&self, task_id: &str, view: &str, (at, now): (i64, i64)) {
        let Some((_, wake)) = self.watched.get() else {
            return;
        };
        let mut held = self.held();
        if held.is_known(task_id, view, (at, now)) {
            return;
        }
        let views = held.shown.entry(task_id.to_owned()).or_default();
        match views.iter_mut().find(|(one, _)| **one == *view) {
            Some((_, before)) if *before >= at => return,
            Some((_, before)) => *before = at,
            None => views.push((view.into(), at)),
        }
        drop(held);
        wake.offer(());
    }

    /// A read no window shows had a task's card so: it is looked at again as one shown is, but nobody saw it so.
    pub fn read_unseen(&self, task_id: &str, view: &str, (at, now): (i64, i64)) {
        let Some((_, wake)) = self.watched.get() else {
            return;
        };
        let mut held = self.held();
        if held.is_known(task_id, view, (at, now)) || held.shown.contains_key(task_id) {
            return;
        }
        held.shown.insert(task_id.to_owned(), Views::new());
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

    fn so(view: &str, to: i64, now: i64) -> Look<'_> {
        Look {
            view: Some(view),
            held_to: &[],
            to,
            now,
            said: false,
            settled: false,
            turns_at: None,
        }
    }

    #[test]
    fn a_card_shown_is_looked_at_once_until_it_is_old() {
        let looked = Looked::default();
        looked.shown("task_a", "[]", (9, 0));
        assert!(looked.to_look_at(1).0.is_empty(), "nobody watches yet");
        looked.watched(7, Queue::unbounded());
        assert!(looked.is_since_opening(8) && !looked.is_since_opening(7));
        looked.shown("task_a", "[1]", (9, 0));
        looked.shown("task_b", "[2]", (9, 0));
        let (first, more) = looked.to_look_at(1);
        assert_eq!((first.len(), more), (1, true));
        looked.worked_out(
            "task_a",
            Look {
                held_to: &[("[1]".into(), 9)],
                turns_at: Some(500),
                ..so("[3]", 9, 100)
            },
        );
        looked.worked_out(
            "task_b",
            Look {
                settled: true,
                ..so("[2]", 9, 100)
            },
        );
        assert!(looked.stands("task_a", "[3]", 9));
        assert_eq!(looked.turns_at("task_a", "[3]"), Some(500));
        assert_eq!(looked.turns_at("task_a", "[1]"), None);
        assert!(!looked.stands("task_a", "[3]", 10), "it moved since");
        assert!(
            !looked.stands("task_a", "[1]", 9),
            "a read of before it was written"
        );
        looked.shown("task_a", "[3]", (9, 200));
        looked.shown("task_b", "[2]", (9, 100_000));
        assert!(looked.to_look_at(4).0.is_empty());
        looked.shown("task_a", "[3]", (9, 100 + KEPT_FOR));
        assert_eq!(looked.to_look_at(4).0.len(), 1);
    }

    #[test]
    fn a_card_no_window_was_shown_is_looked_at_and_shown_to_nobody() {
        let looked = Looked::default();
        looked.watched(7, Queue::unbounded());
        looked.read_unseen("task_a", "[1]", (9, 0));
        assert_eq!(looked.to_look_at(4).0, ["task_a"]);
        assert!(looked.shown_of("task_a").is_empty());
        looked.shown("task_a", "[1]", (9, 0));
        looked.read_unseen("task_a", "[2]", (9, 0));
        assert_eq!(looked.shown_of("task_a"), [("[1]".into(), 9)]);
        looked.worked_out("task_a", so("[1]", 9, 0));
        looked.read_unseen("task_a", "[1]", (9, 1));
        assert!(looked.to_look_at(4).0.is_empty(), "worked out just now");
    }

    #[test]
    fn what_a_read_showed_while_a_card_was_looked_at_is_left_to_the_next_look() {
        let looked = Looked::default();
        looked.watched(7, Queue::unbounded());
        looked.worked_out("task_a", so("[1]", 8, 0));
        looked.shown("task_a", "[2]", (9, 1));
        let held_to = looked.shown_of("task_a");
        assert_eq!(held_to, [("[2]".into(), 9)]);
        looked.shown("task_a", "[3]", (9, 1));
        looked.worked_out(
            "task_a",
            Look {
                held_to: &held_to,
                ..so("[1]", 9, 1)
            },
        );
        assert_eq!(looked.shown_of("task_a"), [("[3]".into(), 9)]);
        looked.worked_out("task_a", so("[3]", 10, 1));
        assert!(looked.shown_of("task_a").is_empty());
    }

    #[test]
    fn what_was_read_before_a_card_was_said_is_not_looked_at_for_its_reader_hears_it() {
        let looked = Looked::default();
        looked.watched(7, Queue::unbounded());
        looked.shown("task_a", "[2]", (9, 1));
        looked.shown("task_a", "[3]", (10, 1));
        looked.worked_out(
            "task_a",
            Look {
                said: true,
                ..so("[1]", 9, 1)
            },
        );
        assert_eq!(looked.shown_of("task_a"), [("[3]".into(), 10)]);
        looked.worked_out("task_a", so("[3]", 10, 1));
        // A read that took its time, from before it was said.
        looked.shown("task_a", "[2]", (9, 2));
        assert!(looked.shown_of("task_a").is_empty());
        looked.shown("task_a", "[2]", (11, 2));
        assert_eq!(looked.to_look_at(4).0.len(), 1);
    }
}
