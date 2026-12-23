//! The browser engine fetched before anything needs it, so the first page, artifact or diagram doesn't wait on a download
//! of some 100 MB: once a project is open and nothing has been pressed in the window for a minute. Once a launch; what came
//! is kept, so the next goes on from there. Never on a connection the system says is counted, nor on battery, as unpacking
//! it is a good while of a core. What needs the engine meanwhile doesn't wait for any of this: it asks for it at once, and
//! joins a download under way.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use althar_shell::services::Services;
use althar_shell::system::metered::is_metered;
use althar_window::views::WindowView;
use gpui_kit::{App, AsyncApp, Entity};

use crate::pages;

/// How long nothing has been pressed in the window.
const RESTS: Duration = Duration::from_secs(60);

/// How long to rest before it, or none where it isn't fetched ahead: a build that is driven rests while it is measured, so
/// there only a spec that asks for it (`ALTHAR_ENGINE_AHEAD`, in ms) has it.
fn rests() -> Option<Duration> {
    #[cfg(feature = "test-hooks")]
    if std::env::var_os("ALTHAR_DRIVER").is_some() {
        let asked = std::env::var("ALTHAR_ENGINE_AHEAD").ok()?;
        return asked.parse().ok().map(Duration::from_millis);
    }
    Some(RESTS)
}

/// Whether now is a time to fetch it, what the window says and what the system says of the computer read apart, as the
/// second may take a moment.
fn is_time(rested: Duration, rests: Duration, has_project: bool) -> bool {
    has_project && rested >= rests
}

/// Fetches the engine once `view`'s window has rested, once a launch whichever window it is.
pub fn watch(view: &Entity<WindowView>, services: Arc<Services>, cx: &mut App) {
    static WATCHED: AtomicBool = AtomicBool::new(false);
    let Some(rests) = rests() else { return };
    if WATCHED.swap(true, Ordering::SeqCst) {
        return;
    }
    let view = view.downgrade();
    cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            cx.background_executor().timer(rests / 4).await;
            if pages::needs_no_engine() {
                return;
            }
            let Ok(now) = view.read_with(cx, |view, _| {
                is_time(view.rested(), rests, view.has_project())
            }) else {
                // Its window has gone: the next one opened watches.
                WATCHED.store(false, Ordering::SeqCst);
                return;
            };
            if !now {
                continue;
            }
            let services = services.clone();
            let fetched = cx.background_executor().spawn(async move {
                let not_now = services.attention().on_battery() || is_metered();
                if !not_now {
                    pages::fetch_ahead();
                }
                !not_now
            });
            if fetched.await {
                return;
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_fetched_once_a_project_is_open_and_the_window_has_rested() {
        assert!(!is_time(RESTS, RESTS, false));
        assert!(!is_time(RESTS - Duration::from_secs(1), RESTS, true));
        assert!(is_time(RESTS, RESTS, true));
    }
}
