//! How Althar's window is dressed (apps/desktop/src/main/windows/windowOptions.ts and desktopChrome.ts, ADR-098): on a Mac
//! the title bar is clear, with the system's traffic lights inset over the tabs; on Windows and Linux there is none, and
//! the tabs' bar draws the window's buttons in the desktop's own manner; and on Linux alone, where an X11 window manager
//! can't move a window with no frame, the window keeps the system's. The shell works out which
//! (`althar_shell::windows::chrome`), from what it kept of the last launch and what the desktop says now, and follows it
//! as it changes; whether the window has a frame is decided once, as it can't change on a window that is open.
//!
//! A window with no frame on Linux is resized by its own edges, as Chromium's is ([`with_edges`]); macOS and Windows resize
//! theirs themselves.

use std::cell::Cell;
use std::path::Path;

use althar_kit_chrome::title_bar::Lights;
use althar_kit_chrome::window_buttons::{
    WindowButtonName, WindowButtonsLook, WindowButtonsTone, WindowControls,
};
use althar_kit_chrome::window_drag::BarDoubleClick;
use althar_shell::windows::chrome::{
    DesktopLook, FIRST_CHROME_WAIT, FollowedChrome, SystemOptions, chrome_of,
    follow_desktop_chrome, system_sources,
};
use althar_shell::windows::desktop::{
    ButtonsLook, ButtonsTone, ChromeKind, DesktopChrome, WindowButton, decide_chrome,
};
use althar_window::shared::window::accent::Rgb;
use althar_window::views::{Frame, WindowChrome};
use gpui_kit::{
    App, Bounds, Context, CursorStyle, Div, Entity, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Point, Render, ResizeEdge, Size, Styled, TitlebarOptions, Window,
    WindowDecorations, canvas, div, point, px,
};

/// Where a Mac's traffic lights are, from the window's corner.
const LIGHTS: (f32, f32) = (16.0, 14.0);
/// Chromium's edges for resizing a window with no frame, and its corners.
const EDGE: Pixels = px(5.0);
const CORNER: Pixels = px(16.0);

/// The desktop's word on the window's dress, followed from the app's start.
pub struct Chrome {
    followed: FollowedChrome,
    /// Whether the window has the system's frame, once the first was opened.
    framed: Cell<Option<bool>>,
}

impl Chrome {
    /// Starts reading the desktop, off this thread, so the first window has its word as it opens.
    pub fn start(profile: &Path) -> Chrome {
        Chrome {
            followed: follow_desktop_chrome(system_sources(SystemOptions::of_process(Some(
                profile.to_owned(),
            )))),
            framed: Cell::new(None),
        }
    }

    /// The dress of a window opening now.
    pub fn now(&self) -> DesktopChrome {
        let look = self.followed.first(FIRST_CHROME_WAIT);
        let framed = self.framed.get().unwrap_or_else(|| {
            let framed = decide_chrome(&look.facts).kind == ChromeKind::Frame;
            self.framed.set(Some(framed));
            framed
        });
        chrome_of(&look, framed)
    }

    /// The system's accent, as the desktop says it now; none where it says none, or hasn't yet.
    pub fn accent(&self) -> Option<Rgb> {
        let accent = self.followed.current().accent?;
        Some(Rgb {
            r: accent.r,
            g: accent.g,
            b: accent.b,
        })
    }

    /// Whether a double-click on a bar maximizes, as the desktop has it.
    pub fn double_click(&self) -> BarDoubleClick {
        BarDoubleClick {
            maximizes: self
                .followed
                .current()
                .facts
                .double_click_maximizes
                .unwrap_or(true),
            toggle: althar_window::views::chrome::buttons::toggle_maximize,
        }
    }

    /// Ends what follows the desktop, as Althar quits: its monitors are programs of their own.
    pub fn stop(&self) {
        self.followed.stop();
    }

    /// Says each change of the desktop's on `changed`, for the window's thread to read [`Chrome::now`] again.
    pub fn follow(&self, changed: async_channel::Sender<()>) {
        // Followed for as long as the app runs.
        let _ = self.followed.follow(move |_: &DesktopLook| {
            let _ = changed.try_send(());
        });
    }
}

/// The bar's buttons for what the desktop says (`controlsFor`).
pub fn window_chrome(chrome: &DesktopChrome) -> WindowChrome {
    let look = match (chrome.decision.kind, chrome.decision.look) {
        (ChromeKind::Mac, _) => {
            return WindowChrome {
                lights: Lights::Space,
                controls: None,
            };
        }
        (ChromeKind::Drawn, Some(look)) => look,
        _ => return WindowChrome::default(),
    };
    let names = |buttons: &[WindowButton]| {
        buttons
            .iter()
            .map(|button| match button {
                WindowButton::Close => WindowButtonName::Close,
                WindowButton::Minimize => WindowButtonName::Minimize,
                WindowButton::Maximize => WindowButtonName::Maximize,
            })
            .collect()
    };
    WindowChrome {
        lights: Lights::Drawn,
        controls: Some(WindowControls {
            look: match look {
                ButtonsLook::Gnome => WindowButtonsLook::Gnome,
                ButtonsLook::Kde => WindowButtonsLook::Kde,
                ButtonsLook::Windows => WindowButtonsLook::Windows,
            },
            tone: chrome.decision.tone.map(|tone| match tone {
                ButtonsTone::Adwaita => WindowButtonsTone::Adwaita,
                ButtonsTone::Legacy => WindowButtonsTone::Legacy,
                ButtonsTone::Yaru => WindowButtonsTone::Yaru,
            }),
            start: names(&chrome.layout.start),
            end: names(&chrome.layout.end),
        }),
    }
}

/// The window's title bar and frame, for how it is dressed.
pub fn dress(chrome: &DesktopChrome, title: String) -> (TitlebarOptions, WindowDecorations) {
    let framed = chrome.decision.kind == ChromeKind::Frame;
    (
        TitlebarOptions {
            title: Some(title.into()),
            // Clear on a Mac, under the tabs; none on Windows, whose window keeps its shadow and its snapping.
            appears_transparent: !framed,
            traffic_light_position: Some(point(px(LIGHTS.0), px(LIGHTS.1))),
        },
        if framed || cfg!(target_os = "macos") {
            WindowDecorations::Server
        } else {
            WindowDecorations::Client
        },
    )
}

/// A window that draws its own bar goes without the window manager's frame on X11 too where nothing composites the
/// screen: GPUI gives one up only under a compositor, for the shadow and the round corners such a window may draw round
/// itself, and Althar's draws neither, as Electron's had none there. Asked of the window manager as GPUI asks it.
#[cfg(target_os = "linux")]
pub fn without_frame(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::protocol::xproto::{ConnectionExt as _, PropMode};
    use x11rb::wrapper::ConnectionExt as _;

    if matches!(
        window.window_decorations(),
        gpui_kit::Decorations::Client { .. }
    ) {
        return;
    }
    let id = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Xcb(handle)) => handle.window.get(),
        _ => return,
    };
    let asked = (|| -> Result<(), Box<dyn std::error::Error>> {
        let (connection, _) = x11rb::connect(None)?;
        let hints = connection
            .intern_atom(false, b"_MOTIF_WM_HINTS")?
            .reply()?
            .atom;
        // The decorations are what is said (the second bit), and there are none.
        connection
            .change_property32(PropMode::REPLACE, id, hints, hints, &[2, 0, 0, 0, 0])?
            .check()?;
        Ok(())
    })();
    if let Err(error) = asked {
        eprintln!("The window manager's frame stays: {error}");
    }
}

#[cfg(not(target_os = "linux"))]
pub fn without_frame(_window: &Window) {}

/// Puts a window where AppKit centres one, a little above the middle, as Electron asks it to: GPUI centres by the middle.
#[cfg(target_os = "macos")]
pub fn centre(window: &Window) {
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
            let _: () = msg_send![window, center];
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn centre(_window: &Window) {}

/// The edge or corner `at` is on, in a window of `size`; none inside it.
fn edge_at(at: Point<Pixels>, size: Size<Pixels>) -> Option<ResizeEdge> {
    let (left, top) = (at.x < EDGE, at.y < EDGE);
    let (right, bottom) = (at.x >= size.width - EDGE, at.y >= size.height - EDGE);
    if !(left || top || right || bottom) {
        return None;
    }
    // A corner reaches along both of its edges.
    let (near_left, near_top) = (at.x < CORNER, at.y < CORNER);
    let (near_right, near_bottom) = (at.x >= size.width - CORNER, at.y >= size.height - CORNER);
    Some(match (near_left, near_right, near_top, near_bottom) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (_, true, true, _) => ResizeEdge::TopRight,
        (true, _, _, true) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        _ if left => ResizeEdge::Left,
        _ if right => ResizeEdge::Right,
        _ if top => ResizeEdge::Top,
        _ => ResizeEdge::Bottom,
    })
}

fn cursor_of(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// The OS window's root: its frame, and the edges the window is resized by where the system draws none.
pub struct Edged {
    pub frame: Entity<Frame>,
    /// The system draws the window's frame, and resizes it by that.
    framed: bool,
}

impl Edged {
    pub fn new(frame: Entity<Frame>, framed: bool) -> Edged {
        Edged { frame, framed }
    }
}

impl Render for Edged {
    fn render(&mut self, window: &mut Window, _: &mut Context<Edged>) -> impl IntoElement {
        // As Chromium has it on Linux, by the display's scale and not the page's zoom.
        let scale = window.scale_factor() / window.page_zoom();
        gpui_kit::keep_descenders(cfg!(target_os = "linux") && scale > 1.001);
        with_edges(
            div().size_full().child(self.frame.clone()),
            self.framed,
            window,
        )
    }
}

/// A window's root with its edges: on Linux, with no frame of the system's, they resize it while it isn't maximized or in
/// full screen; elsewhere and otherwise, nothing more than the root.
fn with_edges(root: Div, framed: bool, window: &Window) -> Div {
    let resizes =
        cfg!(target_os = "linux") && !framed && !window.is_maximized() && !window.is_fullscreen();
    if !resizes {
        return root;
    }
    // The four strips along the edges, over what is under them: what is pressed on one is the edge.
    let strip = |id: &'static str| {
        div()
            .id(id)
            .absolute()
            .occlude()
            .on_mouse_down(MouseButton::Left, |event, window, cx| {
                if let Some(edge) = edge_at(event.position, window.viewport_size()) {
                    cx.stop_propagation();
                    window.start_window_resize(edge);
                }
            })
            // The pointer's shape by where on the strip it is, asked again as it moves.
            .on_mouse_move(|_, window, _| window.refresh())
            .child(
                canvas(
                    |bounds: Bounds<Pixels>, window, _: &mut App| {
                        window.insert_hitbox(bounds, gpui_kit::HitboxBehavior::Normal)
                    },
                    |_, hitbox, window, _| {
                        if let Some(edge) = edge_at(window.mouse_position(), window.viewport_size())
                        {
                            window.set_cursor_style(cursor_of(edge), &hitbox);
                        }
                    },
                )
                .size_full(),
            )
    };
    root.relative()
        .child(strip("edge-top").top_0().left_0().right_0().h(EDGE))
        .child(strip("edge-bottom").bottom_0().left_0().right_0().h(EDGE))
        .child(strip("edge-left").top_0().bottom_0().left_0().w(EDGE))
        .child(strip("edge-right").top_0().bottom_0().right_0().w(EDGE))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use althar_shell::windows::desktop::{default_layout, facts_from_env};
    use gpui_kit::size;

    use super::*;

    fn on(platform: &str, env: &[(&str, &str)]) -> DesktopChrome {
        let env: HashMap<&str, &str> = env.iter().copied().collect();
        let facts = facts_from_env(platform, &|name| env.get(name).map(|v| (*v).to_owned()));
        let layout = default_layout(facts.family);
        let mut chrome = chrome_of(
            &DesktopLook {
                facts,
                layouts: HashMap::new(),
                accent: None,
            },
            false,
        );
        chrome.layout = layout;
        chrome
    }

    #[test]
    fn keeps_a_macs_lights_and_draws_windows_and_a_desktops_buttons_as_each_has_them() {
        let mac = on("darwin", &[]);
        assert_eq!(window_chrome(&mac).lights, Lights::Space);
        let windows = window_chrome(&on("win32", &[]));
        let controls = windows.controls.expect("buttons");
        assert_eq!(
            (windows.lights, controls.look),
            (Lights::Drawn, WindowButtonsLook::Windows)
        );
        assert_eq!(
            controls.end,
            [
                WindowButtonName::Minimize,
                WindowButtonName::Maximize,
                WindowButtonName::Close
            ]
        );
        let kde = on(
            "linux",
            &[
                ("XDG_CURRENT_DESKTOP", "KDE"),
                ("XDG_SESSION_TYPE", "wayland"),
            ],
        );
        let drawn = window_chrome(&kde);
        assert_eq!(
            drawn.controls.map(|controls| controls.look),
            Some(WindowButtonsLook::Kde)
        );
        let (bar, decorations) = dress(&kde, "Althar".into());
        assert!(bar.appears_transparent);
        if cfg!(target_os = "linux") {
            assert_eq!(decorations, WindowDecorations::Client);
        }
    }

    #[test]
    fn finds_the_edge_the_pointer_is_on_and_its_corners_along_both() {
        let window = size(px(800.0), px(600.0));
        let at = |x: f32, y: f32| edge_at(point(px(x), px(y)), window);
        assert_eq!(at(400.0, 300.0), None);
        assert_eq!(at(2.0, 300.0), Some(ResizeEdge::Left));
        assert_eq!(at(798.0, 300.0), Some(ResizeEdge::Right));
        assert_eq!(at(400.0, 1.0), Some(ResizeEdge::Top));
        assert_eq!(at(400.0, 599.0), Some(ResizeEdge::Bottom));
        assert_eq!(at(12.0, 1.0), Some(ResizeEdge::TopLeft));
        assert_eq!(at(799.0, 588.0), Some(ResizeEdge::BottomRight));
        assert_eq!(at(12.0, 12.0), None);
    }
}
