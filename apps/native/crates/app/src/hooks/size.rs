//! `below <width> <height>`: the window sized under the least a person may make it, as narrow as a page is beside an open
//! panel, which the specs have Electron's do by lowering its least size.

#[cfg(not(windows))]
use gpui_kit::Window;
use gpui_kit::{AnyWindowHandle, AsyncApp, Pixels, Size, px, size};
use serde_json::{Value, json};

pub(super) fn below(
    width: &str,
    height: &str,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let (Ok(width), Ok(height)) = (width.parse::<f32>(), height.parse::<f32>()) else {
        return Err("below takes a width and a height".into());
    };
    let size = size(px(width), px(height));
    #[cfg(windows)]
    if let Some((window, scale)) = {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        cx.update(|cx| {
            window.update(cx, |_, window, _| {
                match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
                    Ok(RawWindowHandle::Win32(handle)) => {
                        Some((handle.hwnd.get(), window.scale_factor()))
                    }
                    _ => None,
                }
            })
        })
        .map_err(|_| "the window has closed".to_owned())?
    } {
        past_the_least(window, scale, size);
    }
    #[cfg(not(windows))]
    cx.update(|cx| window.update(cx, |_, window, _| to(size, window)))
        .map_err(|_| "the window has closed".to_owned())?;
    Ok(json!({}))
}

/// A display of the specs' on Linux has no window manager to hold a window to its least size.
#[cfg(not(any(windows, target_os = "macos")))]
fn to(size: Size<Pixels>, window: &mut Window) {
    window.resize(size);
}

#[cfg(target_os = "macos")]
fn to(size: Size<Pixels>, window: &mut Window) {
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_foundation::NSSize;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    if let Ok(RawWindowHandle::AppKit(handle)) =
        HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
    {
        let view = handle.ns_view.as_ptr().cast::<AnyObject>();
        let least = NSSize::new(
            f64::from(f32::from(size.width)),
            f64::from(f32::from(size.height)),
        );
        // SAFETY: the view of a window that is open, asked on the main thread, where GPUI's windows live.
        unsafe {
            let window: *mut AnyObject = msg_send![view, window];
            if !window.is_null() {
                let _: () = msg_send![window, setContentMinSize: least];
            }
        }
    }
    window.resize(size);
}

/// Past the message Windows asks a window's least size by, which GPUI answers with the one it was opened with. Outside the
/// window's own update, since Windows tells the window its new size before this is done.
#[cfg(windows)]
fn past_the_least(window: isize, scale: f32, size: Size<Pixels>) {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOZORDER,
        SetWindowPos,
    };

    let window = window as HWND;
    let (mut whole, mut inside) = (RECT::default(), RECT::default());
    // SAFETY: a window that has gone meanwhile is refused; both rectangles are this call's own.
    unsafe {
        if GetWindowRect(window, &mut whole) == 0 || GetClientRect(window, &mut inside) == 0 {
            return;
        }
        let device = |side: Pixels| (f32::from(side) * scale).round() as i32;
        SetWindowPos(
            window,
            std::ptr::null_mut(),
            0,
            0,
            device(size.width) + (whole.right - whole.left) - inside.right,
            device(size.height) + (whole.bottom - whole.top) - inside.bottom,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING,
        );
    }
}
