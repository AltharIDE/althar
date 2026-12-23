//! The end-to-end tests' quiet run (`ALTHAR_QUIET`, main/main.ts), so a person can carry on at their Mac while agents run
//! them: no place on the Dock, and nothing becomes the active app or takes the keyboard. The windows are there but drawn
//! clear and let the pointer through; the tests drive them through the hooks, which need neither. The specs ask for it on a
//! Mac alone (apps/desktop/e2e/support.ts), and only a build with their hooks hears it.

use gpui_kit::{App, Window};

/// Whether this run is quiet.
pub fn on() -> bool {
    cfg!(all(target_os = "macos", feature = "test-hooks"))
        && std::env::var("ALTHAR_QUIET").is_ok_and(|on| on == "1")
}

/// Takes Althar off the Dock, where the run is quiet.
pub fn start(cx: &mut App) {
    if on() {
        cx.set_activation_policy(gpui_kit::ActivationPolicy::Accessory);
    }
}

/// Makes Althar the app in front, unless the run is quiet.
pub fn activate(cx: &mut App) {
    if !on() {
        cx.activate(true);
    }
}

/// Draws a window clear and lets the pointer through it, where the run is quiet.
pub fn clear(window: &Window) {
    if on() {
        window.set_mouse_passthrough(true);
        #[cfg(target_os = "macos")]
        set_clear(window);
    }
}

#[cfg(target_os = "macos")]
fn set_clear(window: &Window) {
    use objc2::{msg_send, runtime::AnyObject};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(RawWindowHandle::AppKit(handle)) =
        HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
    else {
        return;
    };
    let view = handle.ns_view.as_ptr().cast::<AnyObject>();
    // SAFETY: the view of a window that is open, asked on the main thread, where GPUI's windows live.
    unsafe {
        let window: *mut AnyObject = msg_send![view, window];
        if !window.is_null() {
            let _: () = msg_send![window, setAlphaValue: 0.0f64];
        }
    }
}
