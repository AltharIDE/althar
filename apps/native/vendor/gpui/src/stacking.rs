//! CSS's stacking order: what is painted, and what the pointer meets, out of the order it is drawn in
//! ([`crate::Window::with_stacking`]).

use crate::scene::PaintOperation;
use smallvec::{SmallVec, smallvec};
use std::ops::Range;

/// Stretches of what is painted. Most stacks have one or two, kept in place, as every frame lists them anew.
type Ranges = SmallVec<[Range<usize>; 2]>;

/// One thing [`crate::Window::with_stacking`] painted or prepainted, by where it is among the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StackMark {
    /// It starts, at this level among what is around it.
    Start(i32),
    /// Its own box is behind it: what is below level 0 in it goes here.
    Content,
    End,
}

/// The order `marks`' things come in, as ranges of the `len` things they are among: each mark is before the thing at its
/// place. `None` where that is the order they are in.
pub(crate) fn stacked(
    marks: impl Iterator<Item = (usize, StackMark)>,
    len: usize,
) -> Option<Ranges> {
    /// A stack being read: what is behind its content, then its content's parts, each with its level.
    #[derive(Default)]
    struct Open {
        level: i32,
        behind: Ranges,
        parts: SmallVec<[(i32, Ranges); 2]>,
    }
    impl Open {
        fn add(&mut self, range: Range<usize>) {
            if range.is_empty() {
                return;
            }
            match self.parts.last_mut() {
                Some((0, ranges)) => ranges.push(range),
                _ => self.parts.push((0, smallvec![range])),
            }
        }

        fn close(mut self, sorted: &mut bool) -> Ranges {
            *sorted &= self.parts.is_sorted_by_key(|(level, _)| *level);
            self.parts.sort_by_key(|(level, _)| *level);
            let mut all = self.behind;
            all.extend(self.parts.into_iter().flat_map(|(_, ranges)| ranges));
            all
        }
    }
    let mut stack = vec![Open::default()];
    let (mut from, mut sorted) = (0, true);
    for (at, mark) in marks {
        let top = stack.last_mut()?;
        top.add(from..at);
        from = at;
        match mark {
            StackMark::Start(level) => stack.push(Open {
                level,
                ..Default::default()
            }),
            StackMark::Content => {
                let own = std::mem::take(&mut top.parts);
                top.behind
                    .extend(own.into_iter().flat_map(|(_, ranges)| ranges));
            }
            StackMark::End => {
                let done = stack.pop()?;
                let level = done.level;
                let ranges = done.close(&mut sorted);
                stack.last_mut()?.parts.push((level, ranges));
            }
        }
    }
    let mut root = stack.pop()?;
    root.add(from..len);
    let all = root.close(&mut sorted);
    (!sorted).then_some(all)
}

/// `operations` in the order CSS stacks them, each layer and loop with all in it kept whole; `None` where they are.
pub(crate) fn stacked_operations(operations: &[PaintOperation]) -> Option<Vec<Range<usize>>> {
    let mut whole = 0usize;
    let marks = operations.iter().enumerate().filter_map(|(at, operation)| {
        match operation {
            PaintOperation::StartLayer | PaintOperation::StartLoop(_) => whole += 1,
            PaintOperation::EndLayer | PaintOperation::EndLoop { .. } => {
                whole = whole.saturating_sub(1)
            }
            // What stacks in a layer or a loop stays as it is painted there.
            PaintOperation::Stack(mark) if whole == 0 => return Some((at, *mark)),
            // What fades as one is a stacking context: what is in it stacks between where it starts and ends.
            PaintOperation::StartGroup(_) if whole == 0 => {
                return Some((at + 1, StackMark::Start(0)));
            }
            PaintOperation::EndGroup if whole == 0 => return Some((at, StackMark::End)),
            _ => {}
        }
        None
    });
    stacked(marks, operations.len()).map(SmallVec::into_vec)
}

/// The hitboxes a frame has out of the order they were inserted in.
#[derive(Default)]
pub(crate) struct StackedHitboxes {
    /// Each mark, before the hitbox at its place.
    pub(crate) marks: Vec<(usize, StackMark)>,
    /// Their order, where it isn't the one they were inserted in.
    pub(crate) order: Option<Vec<usize>>,
}

impl StackedHitboxes {
    pub(crate) fn clear(&mut self) {
        self.marks.clear();
        self.order = None;
    }

    pub(crate) fn sort(&mut self, len: usize) {
        self.order = stacked(self.marks.iter().copied(), len)
            .map(|ranges| ranges.into_iter().flatten().collect());
    }
}

#[cfg(test)]
mod tests {
    use super::{StackMark::*, stacked};

    fn order(marks: &[(usize, super::StackMark)], len: usize) -> Option<Vec<usize>> {
        stacked(marks.iter().copied(), len).map(|all| all.into_iter().flatten().collect())
    }

    #[test]
    fn a_higher_level_comes_after_what_follows_it() {
        // 0, [1 at 3], 2, [3 at 1], 4
        let marks = [(1, Start(3)), (2, End), (3, Start(1)), (4, End)];
        assert_eq!(order(&marks, 5), Some(vec![0, 2, 4, 3, 1]));
    }

    #[test]
    fn what_is_in_order_is_left() {
        assert_eq!(order(&[(1, Start(0)), (2, End)], 3), None);
        assert_eq!(order(&[(2, Start(1)), (3, End)], 3), None);
        assert_eq!(order(&[], 3), None);
    }

    #[test]
    fn a_level_counts_in_its_own_stack_alone() {
        // [0, [1 at 9], 2 at 0], [3 at 1]: 1 comes after 2, and before 3.
        let marks = [
            (0, Start(0)),
            (1, Start(9)),
            (2, End),
            (3, End),
            (3, Start(1)),
            (4, End),
        ];
        assert_eq!(order(&marks, 4), Some(vec![0, 2, 1, 3]));
    }

    #[test]
    fn below_nothing_is_above_its_stacks_own_box() {
        // [0 is its box | 1, [2 at -1]]
        let marks = [
            (0, Start(0)),
            (1, Content),
            (2, Start(-1)),
            (3, End),
            (3, End),
        ];
        assert_eq!(order(&marks, 3), Some(vec![0, 2, 1]));
    }
}
