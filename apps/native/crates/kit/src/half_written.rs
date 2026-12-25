//! What a card in a thread has half written, kept while the card isn't drawn: scrolled far from, or behind another view
//! of the task (packages/ui's `lib/dom/halfWritten.ts`). A card is given the name it is kept under (`memory`), its own
//! among every card's; without one it keeps nothing.

use std::{any::Any, cell::RefCell, collections::VecDeque};

use gpui_kit::SharedString;

/// How many are kept: the last written.
const MOST: usize = 40;

thread_local! {
    static KEPT: RefCell<VecDeque<(SharedString, Box<dyn Any>)>> = RefCell::default();
}

/// What was half written under `memory` as its card was last drawn.
pub fn half_written<T: Clone + 'static>(memory: Option<&SharedString>) -> Option<T> {
    let memory = memory?;
    KEPT.with_borrow(|kept| {
        let (_, words) = kept.iter().find(|(of, _)| of == memory)?;
        words.downcast_ref::<T>().cloned()
    })
}

/// Keeps `now` under `memory` as it is written; nothing where it is sent, saved or put away.
pub fn keep_half_written<T: 'static>(memory: Option<&SharedString>, now: Option<T>) {
    let Some(memory) = memory else { return };
    KEPT.with_borrow_mut(|kept| {
        kept.retain(|(of, _)| of != memory);
        if let Some(now) = now {
            kept.push_back((memory.clone(), Box::new(now)));
        }
        if kept.len() > MOST {
            kept.pop_front();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_forty_each_until_it_is_let_go_of() {
        let of = |n: usize| SharedString::from(format!("many:{n}"));
        for n in 0..45 {
            keep_half_written(Some(&of(n)), Some(n));
        }
        assert_eq!(half_written::<usize>(Some(&of(4))), None);
        assert_eq!(half_written::<usize>(Some(&of(5))), Some(5));
        keep_half_written::<usize>(Some(&of(5)), None);
        assert_eq!(half_written::<usize>(Some(&of(5))), None);
        assert_eq!(half_written::<usize>(None), None);
    }
}
