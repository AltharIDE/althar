//! A window that stands as a panel on Windows, on a real desktop: let the pointer through it and it is no longer what
//! the system finds under the pointer, yet draws all the same; take the pointer again and it is found again; and its
//! shadow is the window manager's drawing of its frame, turned off and on. No person has a Windows machine to try it
//! on, so the system is asked what it sees: the window under a point, the screen's pixel there, the window's styles
//! and the window manager's own attribute.
//!
//! It opens real windows, so it runs where it is asked for by name (`-- --ignored`), on its own step in CI.

#![cfg(windows)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::{
    App, AppContext, AsyncApp, Bounds, Context, IntoElement, ParentElement, Render, Styled,
    TitlebarOptions, Window, WindowBounds, WindowKind, WindowOptions, div, point, px, rgb, size,
};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_NCRENDERING_ENABLED, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetWindowLongPtrW, GetWindowRect,
    WS_EX_LAYERED, WS_EX_TRANSPARENT, WindowFromPoint,
};

/// A window of one colour, which a test changes.
struct Solid {
    colour: u32,
}

impl Render for Solid {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(self.colour)).child("")
    }
}

/// What the system said at each step, kept whole so one run says everything that is off.
#[derive(Debug, Default, Clone)]
struct Seen {
    /// The panel was found by its title.
    found: bool,
    /// Before anything: the window under its centre is the panel, and the screen there is its colour.
    under_before: bool,
    pixel_before: u32,
    /// With the pointer let through: its styles, the window under its centre, and the screen there after the panel
    /// changed colour.
    styles_through: bool,
    under_through: bool,
    pixel_through: u32,
    /// With the pointer taken again.
    styles_after: bool,
    under_after: bool,
    /// The window manager draws the framed window's non-client area: at first, with the shadow off, and with it on.
    shadow_at_first: Option<bool>,
    shadow_off: Option<bool>,
    shadow_on: Option<bool>,
    done: bool,
}

const MAGENTA: u32 = 0xff00ff;
const GREEN: u32 = 0x00ff00;

fn titled(title: &str) -> HWND {
    let wide: Vec<u16> = title.encode_utf16().chain([0]).collect();
    // SAFETY: a null-terminated title; no class asked for.
    unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) }
}

fn centre(hwnd: HWND) -> POINT {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: a window's handle and a rect to fill.
    unsafe { GetWindowRect(hwnd, &mut rect) };
    POINT {
        x: (rect.left + rect.right) / 2,
        y: (rect.top + rect.bottom) / 2,
    }
}

/// Whether the top-level window the system finds at the panel's centre is the panel.
fn under(hwnd: HWND) -> bool {
    // SAFETY: a point on the screen; the window found, if any, asked for its root.
    unsafe {
        let found = WindowFromPoint(centre(hwnd));
        !found.is_null() && GetAncestor(found, GA_ROOT) == hwnd
    }
}

/// The screen's colour at the panel's centre, as 0xRRGGBB.
fn pixel(hwnd: HWND) -> u32 {
    let at = centre(hwnd);
    // SAFETY: the screen's device context, released after the one read.
    let colour = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let colour = GetPixel(screen, at.x, at.y);
        ReleaseDC(std::ptr::null_mut(), screen);
        colour
    };
    // A COLORREF is 0x00BBGGRR.
    ((colour & 0xff) << 16) | (colour & 0xff00) | ((colour >> 16) & 0xff)
}

fn styles_through(hwnd: HWND) -> bool {
    // SAFETY: a window's handle.
    let styles = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    styles & (WS_EX_LAYERED | WS_EX_TRANSPARENT) == (WS_EX_LAYERED | WS_EX_TRANSPARENT)
}

fn frame_drawn(hwnd: HWND) -> Option<bool> {
    let mut enabled = 0i32;
    // SAFETY: a window's handle and a BOOL to fill, of its size.
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_ENABLED as u32,
            (&raw mut enabled).cast(),
            size_of::<i32>() as u32,
        )
    };
    (result >= 0).then_some(enabled != 0)
}

/// Near enough the colour asked for: the screen is the system's, and may carry a colour profile.
fn near(pixel: u32, colour: u32) -> bool {
    (0..3).all(|channel| {
        let of = |value: u32| ((value >> (8 * channel)) & 0xff) as i32;
        (of(pixel) - of(colour)).abs() <= 8
    })
}

async fn wait(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

#[test]
#[ignore = "opens real windows on the desktop: run by name, alone"]
fn a_panel_lets_the_pointer_through_draws_all_the_same_and_drops_its_shadow() {
    let seen = Arc::new(Mutex::new(Seen::default()));
    // A desktop that never draws, or an app that never quits, fails the test rather than stalling it.
    {
        let seen = seen.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(90));
            let seen = seen.lock().unwrap().clone();
            eprintln!("the windows weren't done within 90s: {seen:#?}");
            std::process::exit(1);
        });
    }
    let process = std::process::id();
    let panel_title = format!("althar panel test {process}");
    let framed_title = format!("althar framed test {process}");
    let told = seen.clone();
    gpui_kit::application().run(move |cx: &mut App| {
        cx.spawn(async move |cx: &mut AsyncApp| {
            let open = |cx: &mut App, title: &str, kind: WindowKind, at: f32| {
                cx.open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            point(px(at), px(120.)),
                            size(px(320.), px(240.)),
                        ))),
                        titlebar: Some(TitlebarOptions {
                            title: Some(title.to_owned().into()),
                            ..Default::default()
                        }),
                        kind,
                        ..Default::default()
                    },
                    |_, cx| cx.new(|_| Solid { colour: MAGENTA }),
                )
            };
            // Above every other window, so the screen at its centre is its own.
            let panel = cx
                .update(|cx| open(cx, &panel_title, WindowKind::PopUp, 120.))
                .await
                .expect("the panel");
            let framed = cx
                .update(|cx| open(cx, &framed_title, WindowKind::Normal, 520.))
                .await
                .expect("the framed window");
            wait(cx, 1500).await;
            let hwnd = titled(&panel_title);
            let mut seen = Seen {
                found: !hwnd.is_null(),
                ..Seen::default()
            };
            if seen.found {
                seen.under_before = under(hwnd);
                seen.pixel_before = pixel(hwnd);
                *told.lock().unwrap() = seen.clone();

                let _ = panel.update(cx, |solid, window, cx| {
                    window.set_mouse_passthrough(true);
                    solid.colour = GREEN;
                    cx.notify();
                });
                wait(cx, 1500).await;
                seen.styles_through = styles_through(hwnd);
                seen.under_through = under(hwnd);
                seen.pixel_through = pixel(hwnd);
                *told.lock().unwrap() = seen.clone();

                let _ = panel.update(cx, |_, window, _| window.set_mouse_passthrough(false));
                wait(cx, 500).await;
                seen.styles_after = styles_through(hwnd);
                seen.under_after = under(hwnd);
            }
            let hwnd = titled(&framed_title);
            if !hwnd.is_null() {
                seen.shadow_at_first = frame_drawn(hwnd);
                let _ = framed.update(cx, |_, window, _| window.set_window_shadow(false));
                wait(cx, 300).await;
                seen.shadow_off = frame_drawn(hwnd);
                let _ = framed.update(cx, |_, window, _| window.set_window_shadow(true));
                wait(cx, 300).await;
                seen.shadow_on = frame_drawn(hwnd);
            }
            seen.done = true;
            *told.lock().unwrap() = seen;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    let seen = seen.lock().unwrap().clone();
    println!("{seen:#?}");
    assert!(seen.done && seen.found, "{seen:#?}");
    assert!(
        seen.under_before && near(seen.pixel_before, MAGENTA),
        "the panel wasn't on the screen to begin with: {seen:#?}"
    );
    assert!(
        seen.styles_through && !seen.under_through,
        "the pointer wasn't let through: {seen:#?}"
    );
    assert!(
        near(seen.pixel_through, GREEN),
        "the panel didn't draw while the pointer was let through: {seen:#?}"
    );
    assert!(
        !seen.styles_after && seen.under_after,
        "the pointer wasn't taken again: {seen:#?}"
    );
    assert_eq!(
        (seen.shadow_at_first, seen.shadow_off, seen.shadow_on),
        (Some(true), Some(false), Some(true)),
        "the frame's shadow didn't go and come back: {seen:#?}"
    );
}
