//! What a spec breaks of a window, as a bug in Althar's own code would (`break draw` of the app's hooks).

use std::sync::atomic::{AtomicUsize, Ordering};

static DRAWS: AtomicUsize = AtomicUsize::new(0);
static WINDOWS: AtomicUsize = AtomicUsize::new(0);

/// What a task's conversation says can't be drawn, the next `times` it would be.
pub fn draws(times: usize) {
    DRAWS.store(times, Ordering::SeqCst);
}

/// A window, whatever it shows, can't be drawn the next `times` it would be, from its first frame on.
pub fn windows(times: usize) {
    WINDOWS.store(times, Ordering::SeqCst);
}

/// A window is drawn.
pub(crate) fn window() {
    if broken(&WINDOWS) {
        panic!("a window broke");
    }
}

/// Whether what `left` counts breaks this time.
fn broken(left: &AtomicUsize) -> bool {
    left.try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
        left.checked_sub(1)
    })
    .is_ok()
}

/// A line of a task's conversation is drawn.
pub(crate) fn draw() {
    if broken(&DRAWS) {
        let words = "what broke is said by where it is: “—”";
        // Within a letter, as a slice by a byte that isn't a letter's first.
        println!("{}", &words[..std::hint::black_box(37)]);
    }
}
