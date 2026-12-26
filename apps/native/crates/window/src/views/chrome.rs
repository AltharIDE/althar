//! The window's own buttons in its bar, as the desktop the window sits on has them (the renderer's `useWindowChrome.ts`,
//! ADR-098): on a Mac the system draws its traffic lights and only their room is kept; where the window manager draws the
//! window's frame, or a tiling compositor has none, the bar draws none; elsewhere it draws them in that desktop's manner,
//! in its order and at its end. The app says which ([`WindowView::set_chrome`]), as its shell worked it out.

use althar_kit_chrome::project_tabs::ProjectTabs;
use althar_kit_chrome::title_bar::{Lights, TitleBar, TitleBarProps, TitleBarWindow};
use althar_kit_chrome::window_buttons::WindowControls;
use gpui_kit::{Context, Window};

use super::WindowView;

/// What the window's bar needs of the window's own buttons.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowChrome {
    pub lights: Lights,
    /// With the lights drawn: which buttons, in whose manner, at which end.
    pub controls: Option<WindowControls>,
}

/// Whether the window is in full screen, or a spec has told it that it is: one's window is kept clear of the person's
/// screen, so it never fills it (`fullScreen.spec.ts`).
fn in_full_screen(window: &Window) -> bool {
    #[cfg(feature = "test-hooks")]
    if TOLD_FULL_SCREEN.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    window.is_fullscreen()
}

#[cfg(feature = "test-hooks")]
static TOLD_FULL_SCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Tells the windows they are in full screen, or out of it, as the system does.
#[cfg(feature = "test-hooks")]
pub fn tell_full_screen(on: bool, cx: &mut gpui_kit::App) {
    TOLD_FULL_SCREEN.store(on, std::sync::atomic::Ordering::Relaxed);
    cx.refresh_windows();
}

/// Until the app says: as under the system's own frame, where the bar draws none.
impl Default for WindowChrome {
    fn default() -> WindowChrome {
        WindowChrome {
            lights: Lights::None,
            controls: None,
        }
    }
}

impl WindowChrome {
    /// The lights in the window as it is now: in full screen a Mac draws none, and the tabs move into their room.
    pub fn lights_in(&self, window: &Window) -> Lights {
        if self.lights == Lights::Space && in_full_screen(window) {
            Lights::None
        } else {
            self.lights
        }
    }

    /// The tabs' bar with its buttons doing what they do to the window.
    pub(crate) fn wired(&self, bar: ProjectTabs) -> ProjectTabs {
        if self.lights != Lights::Drawn {
            return bar;
        }
        bar.on_close_window(|_, window, _| window.remove_window())
            .on_minimize(|_, window, _| buttons::minimize(window))
            .on_toggle_maximize(|_, window, _| buttons::toggle_maximize(window))
    }

    /// A bar of the window's own over a screen that has none, as one shown before the workspace opens: without it a
    /// window with no frame couldn't be moved or closed.
    pub(crate) fn bare_bar(&self, window: &Window) -> Option<TitleBar> {
        let lights = self.lights_in(window);
        if lights == Lights::None {
            return None;
        }
        let (bar, on_bar) = self.bar_of(window);
        Some(TitleBar::new("window-bar", bar).window(on_bar))
    }

    /// What a title bar of this window is given: its lights or controls, and what they do.
    pub(crate) fn bar_of(&self, window: &Window) -> (TitleBarProps, TitleBarWindow) {
        let bar = TitleBarProps {
            lights: self.lights_in(window),
            controls: self.controls.clone(),
        };
        let does = TitleBarWindow {
            on_close: std::rc::Rc::new(|window, _| window.remove_window()),
            on_minimize: std::rc::Rc::new(|window, _| buttons::minimize(window)),
            on_toggle_maximize: std::rc::Rc::new(|window, _| buttons::toggle_maximize(window)),
            maximized: Some(buttons::maximized(window)),
        };
        (bar, does)
    }
}

impl WindowView {
    /// Whose manner its bar's buttons are drawn in, as a spec reads it; none where it draws none.
    #[cfg(feature = "test-hooks")]
    pub fn buttons_look(&self) -> Option<althar_kit_chrome::window_buttons::WindowButtonsLook> {
        self.chrome.controls.as_ref().map(|controls| controls.look)
    }

    /// How the window it is in is dressed.
    pub fn set_chrome(&mut self, chrome: WindowChrome, cx: &mut Context<WindowView>) {
        if self.chrome != chrome {
            self.chrome = chrome;
            cx.notify();
        }
    }
}

/// What the bar's buttons do to the window. A spec catches them (`test-hooks`), as it replaces Electron's
/// `BrowserWindow.minimize` and `maximize`: its display has no window manager to do either.
pub mod buttons {
    use gpui_kit::Window;

    #[cfg(feature = "test-hooks")]
    mod caught {
        use std::cell::{Cell, RefCell};

        thread_local! {
            /// What the buttons asked for, once a spec catches it.
            pub static ASKED: RefCell<Option<Vec<&'static str>>> = const { RefCell::new(None) };
            pub static MAXIMIZED: Cell<bool> = const { Cell::new(false) };
        }

        /// Keeps what a button asked for where a spec catches it; whether it did.
        pub fn keep(asked: &'static str) -> bool {
            ASKED.with_borrow_mut(|kept| kept.as_mut().map(|kept| kept.push(asked)).is_some())
        }
    }

    /// Catches what the buttons ask of the window from now on, its maximized state kept here.
    #[cfg(feature = "test-hooks")]
    pub fn catch() {
        caught::ASKED.with_borrow_mut(|asked| *asked = Some(Vec::new()));
    }

    /// What the buttons asked of the window since it was caught.
    #[cfg(feature = "test-hooks")]
    pub fn asked() -> Vec<&'static str> {
        caught::ASKED.with_borrow(|asked| asked.clone().unwrap_or_default())
    }

    pub(crate) fn minimize(window: &Window) {
        #[cfg(feature = "test-hooks")]
        if caught::keep("minimize") {
            return;
        }
        window.minimize_window();
    }

    /// Maximizes the window, or restores it: by its button, and by a double-click on its bar.
    pub fn toggle_maximize(window: &mut Window) {
        #[cfg(feature = "test-hooks")]
        if caught::keep(if caught::MAXIMIZED.get() {
            "unmaximize"
        } else {
            "maximize"
        }) {
            caught::MAXIMIZED.set(!caught::MAXIMIZED.get());
            window.refresh();
            return;
        }
        window.zoom_window();
    }

    pub(crate) fn maximized(window: &Window) -> bool {
        #[cfg(feature = "test-hooks")]
        if caught::ASKED.with_borrow(Option::is_some) {
            return caught::MAXIMIZED.get();
        }
        window.is_maximized()
    }
}
