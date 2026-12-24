//! Where each display stands among the others, from the primary's top left, as Electron's `screen.getAllDisplays` says it.
//! GPUI's Mac displays all say they start at nothing, as it places a window from its display's own corner.

use std::rc::Rc;

use althar_shell::edge::Rect;
use gpui_kit::{App, DisplayId, PlatformDisplay, point, px};

/// The primary display. Wayland has none: there it is the one the others are placed from, else the first, as Chromium's is.
pub fn primary(cx: &App) -> Option<Rc<dyn PlatformDisplay>> {
    cx.primary_display().or_else(|| {
        let displays = cx.displays();
        let first = displays
            .iter()
            .position(|one| one.bounds().origin == point(px(0.), px(0.)));
        displays.into_iter().nth(first.unwrap_or(0))
    })
}

/// Each display, and where it stands.
pub fn places(cx: &App) -> Vec<(DisplayId, Rect)> {
    cx.displays()
        .iter()
        .map(|display| {
            #[cfg(target_os = "macos")]
            let place = place_of(u64::from(display.id()) as u32);
            #[cfg(not(target_os = "macos"))]
            let place = {
                let bounds = display.bounds();
                Rect {
                    x: f64::from(f32::from(bounds.origin.x)),
                    y: f64::from(f32::from(bounds.origin.y)),
                    width: f64::from(f32::from(bounds.size.width)),
                    height: f64::from(f32::from(bounds.size.height)),
                }
            };
            (display.id(), place)
        })
        .collect()
}

/// Where a window placed on a display of `place` is placed from: a Mac's display's own corner, elsewhere the primary's.
pub fn corner(place: Rect) -> (f64, f64) {
    if cfg!(target_os = "macos") {
        (place.x, place.y)
    } else {
        (0.0, 0.0)
    }
}

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGDisplayBounds(display: u32) -> objc2_foundation::NSRect;
    #[cfg(test)]
    fn CGMainDisplayID() -> u32;
}

/// Where a Mac's display stands, in points from the primary's top left.
#[cfg(target_os = "macos")]
fn place_of(display: u32) -> Rect {
    // SAFETY: takes any number, and says an empty rectangle for one that names no display.
    let bounds = unsafe { CGDisplayBounds(display) };
    Rect {
        x: bounds.origin.x,
        y: bounds.origin.y,
        width: bounds.size.width,
        height: bounds.size.height,
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn a_macs_main_display_stands_at_nothing_and_has_a_size() {
        // SAFETY: takes nothing.
        let main = place_of(unsafe { CGMainDisplayID() });
        assert_eq!((main.x, main.y), (0.0, 0.0));
        assert!(main.width > 0.0 && main.height > 0.0, "{main:?}");
    }
}
