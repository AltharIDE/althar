//! A wait that ends when it should, for the driver's hand, whose wheel's notches leave 16 ms apart. GPUI's timer is a Mac's
//! `dispatch_after`, which on a runner ends 15 to 18 ms late at the median and 40 one time in ten, whatever the app says of how
//! its timing matters; a timer the system may not put off ends within a tenth of one (`conformance/budget/timers.m`). What came
//! of the late ones was read as the app's own frames.

use std::time::Duration;

use gpui_kit::AsyncApp;

pub(super) async fn wait(lasts: Duration, cx: &AsyncApp) {
    #[cfg(target_os = "macos")]
    if !lasts.is_zero() {
        let (ends, ended) = async_channel::bounded::<std::time::Instant>(1);
        // A thread for each: a hand waits a few hundred times at most, and only in the specs' build.
        let waits = std::thread::Builder::new()
            .name("hand".into())
            .spawn(move || {
                let asked = std::time::Instant::now();
                if mac::wait(lasts) {
                    let late = asked.elapsed().saturating_sub(lasts);
                    if late.as_millis() > 200 {
                        eprintln!("STALL the hand's own timer of {lasts:?} ended {late:?} late");
                    }
                    let _ = ends.try_send(std::time::Instant::now());
                }
            });
        if waits.is_ok()
            && let Ok(woke) = ended.recv().await
        {
            if woke.elapsed().as_millis() > 200 {
                eprintln!(
                    "STALL the hand's timer had ended {:?} before the window's thread went on",
                    woke.elapsed()
                );
            }
            return;
        }
    }
    cx.background_executor().timer(lasts).await;
}

#[cfg(target_os = "macos")]
mod mac {
    use std::time::Duration;

    /// Holds this thread for as long, by a timer of the kernel's that isn't put off to go with others; false where it gives none.
    pub(super) fn wait(lasts: Duration) -> bool {
        let timer = libc::kevent64_s {
            ident: 1,
            filter: libc::EVFILT_TIMER,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_NSECONDS | libc::NOTE_CRITICAL,
            data: i64::try_from(lasts.as_nanos()).unwrap_or(i64::MAX),
            udata: 0,
            ext: [0, 0],
        };
        let mut ended = timer;
        // SAFETY: the queue is made, used and closed here, and each event given it or taken from it is one of ours.
        unsafe {
            let queue = libc::kqueue();
            if queue < 0 {
                return false;
            }
            let heard = libc::kevent64(queue, &timer, 1, &mut ended, 1, 0, std::ptr::null());
            libc::close(queue);
            heard == 1 && ended.flags & libc::EV_ERROR == 0
        }
    }
}
