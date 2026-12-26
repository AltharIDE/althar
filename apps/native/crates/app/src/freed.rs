//! What the app frees goes back to the system, rather than staying with glibc's malloc. A Mac's and Windows' allocators
//! give it back by themselves.

/// From how many bytes an allocation is a mapping of its own, given back to the system as it is freed.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const MAPPED_FROM: libc::c_int = 256 * 1024;

/// How long after the first screen shows, the person last used the app or turned to another, or a window drew by itself, what
/// is freed goes back: once what either set going is done.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const SETTLED: std::time::Duration = std::time::Duration::from_secs(15);

/// Has glibc's malloc give back the large things the window frees. Left to itself, it raises what it maps on its own to
/// the largest it has seen freed, up to 32 MB, and the next picture decoded or file read stays in a thread's heap for
/// good, under whatever small thing came after it: this repository's README in a task's changes left 120 MB so.
pub fn large_things() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: mallopt takes two integers, and nothing else runs yet.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, MAPPED_FROM);
        libc::mallopt(libc::M_TRIM_THRESHOLD, MAPPED_FROM);
    }
}

/// Gives back what is free in the threads' heaps, which glibc keeps for good, once things have settled: what starting
/// took, or what the person did, as reading back through a long thread. Off the window's thread, and once for all that asks
/// within [`SETTLED`] of the last.
pub fn once_settled(cx: &gpui_kit::App) {
    give_back(true, cx);
}

/// The same, soon after a window drew with no one using it, as its clock turning a minute lays out a whole thread again:
/// given back only as the person was done, what that took stayed until they were back. It puts off nothing that waits, as
/// a window whose load moves draws every few seconds.
pub fn once_drawn(cx: &gpui_kit::App) {
    give_back(false, cx);
}

/// Gives back what is free, [`SETTLED`] after it was last asked for as `used`, or else after it was first.
fn give_back(used: bool, cx: &gpui_kit::App) {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        use std::sync::{Mutex, PoisonError};
        use std::time::Instant;
        /// When what is waited out began, until it is done.
        static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
        let asked = || ASKED.lock().unwrap_or_else(PoisonError::into_inner);
        if !starts(&mut asked(), used, Instant::now()) {
            return;
        }
        let executor = cx.background_executor().clone();
        cx.background_executor()
            .spawn(async move {
                let mut left = SETTLED;
                while !left.is_zero() {
                    executor.timer(left).await;
                    let mut last = asked();
                    left = SETTLED.saturating_sub(last.map_or(SETTLED, |last| last.elapsed()));
                    if left.is_zero() {
                        *last = None;
                    }
                }
                // SAFETY: malloc_trim takes each heap's own lock, as an allocation does.
                unsafe { libc::malloc_trim(0) };
            })
            .detach();
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    let _ = (used, cx);
}

/// Whether to begin waiting, asked at `now`, where `since` is when what is waited out already began: one who uses the app
/// begins it again, and a window that draws by itself doesn't.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn starts(since: &mut Option<std::time::Instant>, used: bool, now: std::time::Instant) -> bool {
    let waits = since.is_some();
    if used || !waits {
        *since = Some(now);
    }
    !waits
}

#[cfg(all(test, target_os = "linux", target_env = "gnu"))]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A window that draws every few seconds by itself would put it off for as long as it does.
    #[test]
    fn a_draw_asks_and_puts_nothing_off() {
        let first = Instant::now();
        let after = first + SETTLED / 3;
        let mut since = None;
        assert!(starts(&mut since, false, first));
        assert!(!starts(&mut since, false, after));
        assert_eq!(since, Some(first));
        assert!(!starts(&mut since, true, after));
        assert_eq!(since, Some(after));
    }
}
