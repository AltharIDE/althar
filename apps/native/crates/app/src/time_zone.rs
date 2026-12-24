//! The computer's time zone, followed as it changes: a laptop that lands somewhere else says its times by the clock there
//! at once, as Chromium does. The zone is kept for some minutes by what reads it (jiff), so it is read afresh here.

use std::time::Duration;

use gpui_kit::{App, AsyncApp};
use jiff::tz::{TimeZone, reset_system_time_zone_cache};

/// How often it is read: a link followed, or a value of Windows', as often as whether the computer is online.
const EVERY: Duration = Duration::from_secs(2);

/// The zone the computer is in now.
fn read() -> TimeZone {
    reset_system_time_zone_cache();
    TimeZone::system()
}

/// Draws every window again as the zone changes.
pub fn follow(cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let reads = |cx: &AsyncApp| cx.background_executor().spawn(async { read() });
        let mut last = reads(cx).await;
        loop {
            cx.background_executor().timer(EVERY).await;
            let now = reads(cx).await;
            if now != last {
                last = now;
                cx.update(|cx| cx.refresh_windows());
            }
        }
    })
    .detach();
}
