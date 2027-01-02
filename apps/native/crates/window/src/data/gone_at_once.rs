//! What the person removed, gone from the window in the frame they pressed it (the renderer's `useGoneAtOnce`,
//! docs/decisions/foundations.md, "The UI is instant"). Each stays hidden by its id until a read without it lands,
//! however many removals overlap and in whatever order their reads come back, so no read from before a removal brings
//! it back for a moment; `back` returns one the runtime kept.

use std::cell::RefCell;
use std::collections::BTreeSet;

#[derive(Default)]
pub struct GoneAtOnce {
    gone: RefCell<BTreeSet<String>>,
}

impl GoneAtOnce {
    pub fn new() -> GoneAtOnce {
        GoneAtOnce::default()
    }

    /// What a read shows without what is gone; none before it is read. A read without one says it is gone: from then
    /// on it is the read's to show.
    pub fn shown<T: Clone>(
        &self,
        items: Option<&[T]>,
        id_of: impl Fn(&T) -> String,
    ) -> Option<Vec<T>> {
        let items = items?;
        let mut gone = self.gone.borrow_mut();
        if !gone.is_empty() {
            let held: BTreeSet<String> = gone
                .iter()
                .filter(|id| items.iter().any(|item| &id_of(item) == *id))
                .cloned()
                .collect();
            if held.len() != gone.len() {
                *gone = held;
            }
        }
        Some(
            items
                .iter()
                .filter(|item| !gone.contains(&id_of(item)))
                .cloned()
                .collect(),
        )
    }

    /// Hides these at once.
    pub fn hide(&self, ids: &[String]) {
        self.gone.borrow_mut().extend(ids.iter().cloned());
    }

    /// Brings one the runtime kept back.
    pub fn back(&self, id: &str) {
        self.gone.borrow_mut().remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(items: Option<Vec<&str>>) -> Vec<&str> {
        items.unwrap_or_default()
    }

    #[test]
    fn hides_what_was_removed_until_a_read_without_it_lands_then_leaves_it_to_the_read() {
        let gone = GoneAtOnce::new();
        let id = |item: &&str| (*item).to_owned();
        let before = ["a", "b", "c"];
        assert_eq!(ids(gone.shown(Some(&before[..]), id)), ["a", "b", "c"]);
        gone.hide(&["b".to_owned()]);
        assert_eq!(ids(gone.shown(Some(&before[..]), id)), ["a", "c"]);
        // A read from before the removal doesn't bring it back, however often it is read.
        assert_eq!(ids(gone.shown(Some(&before[..]), id)), ["a", "c"]);
        // A read without it: from then on it is the read's, so it shows if a later read has it again.
        let after = ["a", "c"];
        assert_eq!(ids(gone.shown(Some(&after[..]), id)), ["a", "c"]);
        assert_eq!(ids(gone.shown(Some(&before[..]), id)), ["a", "b", "c"]);
    }

    #[test]
    fn brings_one_back_and_shows_nothing_before_a_read() {
        let gone = GoneAtOnce::new();
        let id = |item: &&str| (*item).to_owned();
        gone.hide(&["a".to_owned(), "b".to_owned()]);
        assert_eq!(gone.shown::<&str>(None, id), None);
        let items = ["a", "b"];
        assert_eq!(ids(gone.shown(Some(&items[..]), id)), Vec::<&str>::new());
        gone.back("a");
        assert_eq!(ids(gone.shown(Some(&items[..]), id)), ["a"]);
    }
}
