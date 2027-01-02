//! For the specs: the text an agent types held before it reaches the page, as if the page were slow to take it, so a person
//! can be there first. A release never has it.

use std::sync::{Condvar, Mutex, PoisonError};

#[derive(Default)]
struct Hold {
    /// The next text is held.
    on: bool,
    /// One is waiting.
    waiting: bool,
}

static HOLD: Mutex<Hold> = Mutex::new(Hold {
    on: false,
    waiting: false,
});
static LET_GO: Condvar = Condvar::new();

/// Holds the text typed from here on.
pub fn hold() {
    HOLD.lock().unwrap_or_else(PoisonError::into_inner).on = true;
}

/// Whether a text is held now.
pub fn waiting() -> bool {
    (HOLD.lock().unwrap_or_else(PoisonError::into_inner)).waiting
}

/// Lets the text held go, unsent: the person was there first.
pub fn let_go() {
    HOLD.lock().unwrap_or_else(PoisonError::into_inner).on = false;
    LET_GO.notify_all();
}

/// Waits while texts are held: whether this one was, and isn't to be sent.
pub(crate) fn text() -> bool {
    let mut hold = HOLD.lock().unwrap_or_else(PoisonError::into_inner);
    if !hold.on {
        return false;
    }
    hold.waiting = true;
    while hold.on {
        hold = LET_GO.wait(hold).unwrap_or_else(PoisonError::into_inner);
    }
    hold.waiting = false;
    true
}
