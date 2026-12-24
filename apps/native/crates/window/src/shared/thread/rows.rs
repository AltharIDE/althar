//! What a thread's rows are drawn from, for each to be taken from the last frame while it is as it was
//! (`VirtualBlocks::drawn_from`): an agent's words, twenty times a second, then draw the row they are in and not every turn
//! in view.

use std::rc::{Rc, Weak};

use crate::model::moved;

/// What every row is drawn from beside its own block: a thread's head and items as they are held, and all that can have
/// changed what else a row reads. What streams on the thread isn't among it, as it shows in the blocks alone.
///
/// It knows them, and doesn't hold them: a row far from the view keeps what it was measured from for as long as its thread
/// is open, and each page read before it, or change to it, makes them anew.
pub struct RowsOf<H, I> {
    head: Weak<H>,
    items: Weak<I>,
    /// How often the thread's view was told that something changed, and how often any model said so.
    told: u64,
    moved: u64,
    pending: bool,
    /// The time it says things relative to, as it steps.
    tick: i64,
}

impl<H, I> RowsOf<H, I> {
    pub fn new(
        head: &Rc<H>,
        items: &Rc<I>,
        told: u64,
        pending: bool,
        tick: i64,
    ) -> Rc<RowsOf<H, I>> {
        Rc::new(RowsOf {
            head: Rc::downgrade(head),
            items: Rc::downgrade(items),
            told,
            moved: moved(),
            pending,
            tick,
        })
    }
}

impl<H, I> PartialEq for RowsOf<H, I> {
    fn eq(&self, other: &RowsOf<H, I>) -> bool {
        Weak::ptr_eq(&self.head, &other.head)
            && Weak::ptr_eq(&self.items, &other.items)
            && (self.told, self.moved) == (other.told, other.moved)
            && (self.pending, self.tick) == (other.pending, other.tick)
    }
}

/// What a thread was last made of, for it to be made again only as any of it moves.
pub struct MadeOf<H, I> {
    pub head: *const H,
    pub items: *const I,
    /// Counts each press shown and the like, and each word streamed or line printed.
    pub heard: (u64, u64),
    pub pending: bool,
    pub tick: i64,
}

impl<H, I> MadeOf<H, I> {
    /// Whether all but what streams is as it was.
    pub fn but_streams(&self, now: &MadeOf<H, I>) -> bool {
        (self.head, self.items) == (now.head, now.items)
            && self.heard.0 == now.heard.0
            && (self.pending, self.tick) == (now.pending, now.tick)
    }
}

impl<H, I> PartialEq for MadeOf<H, I> {
    fn eq(&self, other: &MadeOf<H, I>) -> bool {
        self.but_streams(other) && self.heard.1 == other.heard.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_as_they_were_until_what_they_are_drawn_from_is_another() {
        let (head, items) = (Rc::new("head"), Rc::new(vec![1]));
        let rows = RowsOf::new(&head, &items, 1, false, 7);
        assert!(rows == RowsOf::new(&head, &items, 1, false, 7));
        // Read again, though it says the same.
        assert!(rows != RowsOf::new(&Rc::new("head"), &items, 1, false, 7));
        assert!(rows != RowsOf::new(&head, &Rc::new(vec![1]), 1, false, 7));
        assert!(rows != RowsOf::new(&head, &items, 2, false, 7));
        assert!(rows != RowsOf::new(&head, &items, 1, true, 7));
        assert!(rows != RowsOf::new(&head, &items, 1, false, 8));
    }

    #[test]
    fn rows_let_go_of_what_they_were_drawn_from_and_know_no_other_for_it() {
        let (head, items) = (Rc::new("head"), Rc::new(vec![1]));
        let rows = RowsOf::new(&head, &items, 1, false, 7);
        let was = Rc::downgrade(&items);
        drop(items);
        assert!(was.upgrade().is_none());
        for _ in 0..8 {
            assert!(rows != RowsOf::new(&head, &Rc::new(vec![1]), 1, false, 7));
        }
    }

    #[test]
    fn a_thread_is_made_again_as_anything_moves_and_only_a_word_is_told_apart() {
        let (head, items) = ("head", vec![1]);
        let made = |heard, pending, tick| MadeOf {
            head: &raw const head,
            items: &raw const items,
            heard,
            pending,
            tick,
        };
        let was = made((1, 1), false, 7);
        assert!(was == made((1, 1), false, 7));
        assert!(was != made((1, 2), false, 7) && was.but_streams(&made((1, 2), false, 7)));
        assert!(!was.but_streams(&made((2, 1), false, 7)));
        assert!(!was.but_streams(&made((1, 1), true, 7)));
        assert!(!was.but_streams(&made((1, 1), false, 8)));
    }
}
