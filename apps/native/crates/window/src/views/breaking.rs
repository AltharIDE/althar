//! What a spec breaks of a window, as a bug in Althar's own code would (`break draw` of the app's hooks).

use std::sync::atomic::{AtomicUsize, Ordering};

static DRAWS: AtomicUsize = AtomicUsize::new(0);

/// What a task's conversation says can't be drawn, the next `times` it would be.
pub fn draws(times: usize) {
    DRAWS.store(times, Ordering::SeqCst);
}

/// A line of a task's conversation is drawn.
pub(crate) fn draw() {
    let left = DRAWS.try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
        left.checked_sub(1)
    });
    if left.is_ok() {
        let words = "what broke is said by where it is: “—”";
        // Within a letter, as a slice by a byte that isn't a letter's first.
        println!("{}", &words[..std::hint::black_box(37)]);
    }
}
