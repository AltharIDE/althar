//! The asides' conversations the window shows right now: a prompt a thread raises itself (a computer-use permission, say)
//! is drawn in the conversation that has it, so where that is already shown the window stays where it is, and anywhere else
//! it goes to the thread, or the person would never see the prompt.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

/// The threads whose conversation the window shows over a project's coordinator. The caller owns it, one for the window.
#[derive(Clone, Default)]
pub struct ShownAsides {
    shown: Rc<RefCell<HashSet<String>>>,
}

/// A project's conversation showing the aside on a thread: until it is dropped (or `release`d), the thread is shown.
pub struct Showing {
    shown: Rc<RefCell<HashSet<String>>>,
    thread_id: String,
}

impl Showing {
    /// The conversation no longer shows the aside.
    pub fn release(self) {}
}

impl Drop for Showing {
    fn drop(&mut self) {
        self.shown.borrow_mut().remove(&self.thread_id);
    }
}

impl ShownAsides {
    pub fn new() -> ShownAsides {
        ShownAsides::default()
    }

    /// A project's conversation shows the aside on `thread_id`, until the returned guard is released.
    pub fn showing_aside(&self, thread_id: &str) -> Showing {
        self.shown.borrow_mut().insert(thread_id.to_owned());
        Showing {
            shown: Rc::clone(&self.shown),
            thread_id: thread_id.to_owned(),
        }
    }

    /// Whether the window already shows the thread's conversation, over a project's coordinator, so its prompt is in view.
    pub fn stays_in_place(&self, thread_id: &str) -> bool {
        self.shown.borrow().contains(thread_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_in_place_for_a_thread_only_while_its_aside_is_shown() {
        let asides = ShownAsides::new();
        assert!(!asides.stays_in_place("th1"));
        let showing = asides.showing_aside("th1");
        assert!(asides.stays_in_place("th1"));
        assert!(!asides.stays_in_place("th2"));
        showing.release();
        assert!(!asides.stays_in_place("th1"));
    }
}
