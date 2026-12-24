//! A change's lines as the kit draws them, made once from what was read: a change of thousands of lines is drawn many times
//! over as it is scrolled and commented on.

use std::any::Any;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use althar_kit_reads::diff::DiffLines;

/// How many changes' lines are kept: a few windows' at once.
const KEPT: usize = 4;

thread_local! {
    static LINES: RefCell<VecDeque<(Rc<dyn Any>, DiffLines)>> = const { RefCell::new(VecDeque::new()) };
}

/// The lines `made` of `read`, or those made of it before.
pub fn lines_of<T: 'static>(read: &Rc<T>, made: impl FnOnce(&T) -> DiffLines) -> DiffLines {
    let read: Rc<dyn Any> = read.clone();
    let kept = LINES.with_borrow(|kept| {
        let same = |(of, _): &&(Rc<dyn Any>, DiffLines)| Rc::ptr_eq(of, &read);
        kept.iter().find(same).map(|(_, lines)| lines.clone())
    });
    kept.unwrap_or_else(|| {
        let lines = made(read.downcast_ref().expect("what it was given"));
        LINES.with_borrow_mut(|kept| {
            if kept.len() == KEPT {
                kept.pop_front();
            }
            kept.push_back((read, lines.clone()));
        });
        lines
    })
}
