//! Althar's OS windows from when they are asked for until they are open: which workspace each is on, and what it holds,
//! `F`, by its handle, `H`, once it has one. One that can't be drawn from its first frame is found here, as it isn't among
//! those open yet.

use std::cell::{Cell, RefCell};

struct One<F, H> {
    nth: u64,
    id: String,
    holds: F,
    handle: Option<H>,
}

pub(crate) struct UnderWay<F, H> {
    asked: Cell<u64>,
    under_way: RefCell<Vec<One<F, H>>>,
}

impl<F, H> Default for UnderWay<F, H> {
    fn default() -> UnderWay<F, H> {
        UnderWay {
            asked: Cell::new(0),
            under_way: RefCell::default(),
        }
    }
}

impl<F, H: PartialEq> UnderWay<F, H> {
    /// One is asked for, on the workspace `id`: its number.
    pub fn begins(&self, id: &str, holds: F) -> u64 {
        self.asked.set(self.asked.get() + 1);
        let nth = self.asked.get();
        self.under_way.borrow_mut().push(One {
            nth,
            id: id.to_owned(),
            holds,
            handle: None,
        });
        nth
    }

    /// The system made it, and it is about to be drawn.
    pub fn made(&self, nth: u64, handle: H) {
        let mut under_way = self.under_way.borrow_mut();
        if let Some(one) = under_way.iter_mut().find(|one| one.nth == nth) {
            one.handle = Some(handle);
        }
    }

    /// The first frame of the one of this handle couldn't be drawn: what it holds. It is opening no more.
    pub fn broke(&self, handle: &H) -> Option<F> {
        self.take(|one| one.handle.as_ref() == Some(handle))
    }

    /// It is open, or won't: whether it was still opening.
    pub fn ends(&self, nth: u64) -> bool {
        self.take(|one| one.nth == nth).is_some()
    }

    /// Whether one is opening on the workspace `id`.
    pub fn has(&self, id: &str) -> bool {
        self.under_way.borrow().iter().any(|one| one.id == id)
    }

    pub fn is_empty(&self) -> bool {
        self.under_way.borrow().is_empty()
    }

    fn take(&self, is: impl Fn(&One<F, H>) -> bool) -> Option<F> {
        let mut under_way = self.under_way.borrow_mut();
        let at = under_way.iter().position(is)?;
        Some(under_way.remove(at).holds)
    }
}

#[cfg(test)]
mod tests {
    use super::UnderWay;

    /// One that broke as it was first drawn is opening no more, and the one opened in its place, on the same workspace, is
    /// not ended by it.
    #[test]
    fn one_that_broke_leaves_the_one_that_opens_in_its_place() {
        let opening = UnderWay::default();
        let first = opening.begins("local", "a frame");
        assert_eq!(opening.broke(&7), None, "the system hasn't made it");
        opening.made(first, 7);
        assert_eq!(opening.broke(&7), Some("a frame"));
        assert!(!opening.has("local"));
        let again = opening.begins("local", "a frame");
        opening.made(again, 8);
        assert!(!opening.ends(first));
        assert!(opening.has("local"));
        assert!(opening.ends(again));
        assert!(opening.is_empty());
    }
}
