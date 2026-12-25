//! `lib/dom/keptRow`: the row the arrows are on in a list its field keeps the focus of. Once moved to, by the keys or the
//! pointer, it is kept by its id: where the list changes under it, Enter still takes the row that is lit, not the one that
//! took its place. Untouched it is the first, whichever that is, and one that is gone gives way to the row now there.

/// Which row it is, and what it is, once moved to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptRow<Id> {
    at: usize,
    on: Option<Id>,
}

impl<Id> Default for KeptRow<Id> {
    fn default() -> KeptRow<Id> {
        KeptRow { at: 0, on: None }
    }
}

impl<Id: PartialEq> KeptRow<Id> {
    /// Where it is among `ids`, the list as it is drawn now; it stays there until the list is drawn again.
    pub fn among<'a>(&mut self, ids: impl IntoIterator<Item = &'a Id>) -> usize
    where
        Id: 'a,
    {
        let (mut count, mut found) = (0, None);
        for id in ids {
            if found.is_none() && self.on.as_ref() == Some(id) {
                found = Some(count);
            }
            count += 1;
        }
        // None listed, as an answer is on its way, forgets nothing.
        if found.is_none() && count > 0 {
            self.on = None;
        }
        self.at = found.unwrap_or(self.at).min(count.saturating_sub(1));
        self.at
    }

    /// Where it was as the list was last drawn.
    pub fn at(&self) -> usize {
        self.at
    }

    /// Moves to the row at `at`, which is `on`.
    pub fn move_to(&mut self, at: usize, on: Option<Id>) {
        (self.at, self.on) = (at, on);
    }

    /// Back to the first, as words typed anew find other rows.
    pub fn first(&mut self) {
        self.move_to(0, None);
    }
}

#[cfg(test)]
mod tests {
    use super::KeptRow;

    #[test]
    fn it_is_the_row_moved_to_wherever_that_goes_and_the_first_until_then() {
        let mut row = KeptRow::<&str>::default();
        assert_eq!(row.among(&["a", "b"]), 0);
        assert_eq!(row.among(&["new", "a", "b"]), 0);
        row.move_to(2, Some("b"));
        assert_eq!(row.among(&["b", "new", "a"]), 0);
        assert_eq!(row.among(&["newer", "new", "a", "b"]), 3);
        // Nothing listed for a moment: it is still the one.
        assert_eq!(row.among(&[]), 0);
        assert_eq!(row.among(&["a", "b"]), 1);
        // Gone, the one now there; and it doesn't jump back.
        assert_eq!(row.among(&["a"]), 0);
        assert_eq!(row.among(&["a", "b"]), 0);
        row.move_to(1, Some("b"));
        row.first();
        assert_eq!(row.among(&["b", "a"]), 0);
    }
}
