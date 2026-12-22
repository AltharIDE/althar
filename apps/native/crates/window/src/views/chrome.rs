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
        if self.lights == Lights::Space && window.is_fullscreen() {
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
            .on_minimize(|_, window, _| window.minimize_window())
            .on_toggle_maximize(|_, window, _| window.zoom_window())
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
            on_minimize: std::rc::Rc::new(|window, _| window.minimize_window()),
            on_toggle_maximize: std::rc::Rc::new(|window, _| window.zoom_window()),
            maximized: Some(window.is_maximized()),
        };
        (bar, does)
    }
}

impl WindowView {
    /// How the window it is in is dressed.
    pub fn set_chrome(&mut self, chrome: WindowChrome, cx: &mut Context<WindowView>) {
        if self.chrome != chrome {
            self.chrome = chrome;
            cx.notify();
        }
    }
}
