//! The line saying a task's worker is away, put aside, by task: the outage it was put aside for, by since when its worker
//! was away, kept while the window is open, so leaving the task and coming back doesn't bring it back, while the next outage
//! says so again.

use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    static PUT_ASIDE: RefCell<HashMap<String, String>> = RefCell::default();
}

/// Whether the line was put aside for this outage.
pub fn is_put_aside(task_id: &str, since: &str) -> bool {
    PUT_ASIDE.with_borrow(|aside| aside.get(task_id).is_some_and(|of| of == since))
}

pub fn put_aside(task_id: &str, since: &str) {
    PUT_ASIDE.with_borrow_mut(|aside| aside.insert(task_id.to_owned(), since.to_owned()));
}

#[cfg(test)]
mod tests {
    use super::{is_put_aside, put_aside};

    #[test]
    fn put_aside_for_an_outage_it_says_the_next_one() {
        assert!(!is_put_aside("t1", "10:00"));
        put_aside("t1", "10:00");
        assert!(is_put_aside("t1", "10:00"));
        assert!(!is_put_aside("t1", "11:00"));
        assert!(!is_put_aside("t2", "10:00"));
    }
}
