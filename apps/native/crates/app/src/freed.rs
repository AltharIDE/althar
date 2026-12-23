//! What the app frees goes back to the system, rather than staying with glibc's malloc. A Mac's and Windows' allocators
//! give it back by themselves.

/// From how many bytes an allocation is a mapping of its own, given back to the system as it is freed.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const MAPPED_FROM: libc::c_int = 256 * 1024;

/// How long after the first screen shows, or the person turns to another app, what is freed goes back: once what either
/// set going is done.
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
/// took, or what the person did before turning to another app. Off the window's thread, and once where asked for twice.
pub fn once_settled(cx: &gpui_kit::App) {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static ASKED: AtomicBool = AtomicBool::new(false);
        if ASKED.swap(true, Ordering::Relaxed) {
            return;
        }
        let executor = cx.background_executor().clone();
        cx.background_executor()
            .spawn(async move {
                executor.timer(SETTLED).await;
                ASKED.store(false, Ordering::Relaxed);
                // SAFETY: malloc_trim takes each heap's own lock, as an allocation does.
                unsafe { libc::malloc_trim(0) };
            })
            .detach();
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    let _ = cx;
}
