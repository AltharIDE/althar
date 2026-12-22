//! The OS window's root: the windows it holds, one shown. GPUI can't hide, show or move an OS window once it is open, so
//! a workspace's window that Electron would hide (parked while another shows in its place) is a view kept alive here,
//! every screen in it hidden ([`WindowView::set_parked`]), and drawn again as it is shown. Any OS window can draw any of
//! them: a window is an entity, and so is each screen it keeps.

use gpui_kit::{AnyView, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div};

use super::WindowView;

/// The windows an OS window holds, by the id the app keeps each by (its workspace's), and the one shown.
pub struct Frame {
    windows: Vec<(String, Entity<WindowView>)>,
    shown: usize,
    /// What shows over the window shown, as a dialog of the app's does: Manage workspaces.
    over: Option<AnyView>,
}

impl Frame {
    /// An OS window showing `first`.
    pub fn new(id: impl Into<String>, first: Entity<WindowView>) -> Frame {
        Frame {
            windows: vec![(id.into(), first)],
            shown: 0,
            over: None,
        }
    }

    /// The window shown.
    pub fn shown(&self) -> &Entity<WindowView> {
        &self.windows[self.shown].1
    }

    pub fn shown_id(&self) -> &str {
        &self.windows[self.shown].0
    }

    /// A window it holds, shown or parked.
    pub fn window(&self, id: &str) -> Option<&Entity<WindowView>> {
        self.windows
            .iter()
            .find(|(one, _)| one == id)
            .map(|(_, window)| window)
    }

    /// The ids of the windows it holds, in the order they came.
    pub fn ids(&self) -> Vec<String> {
        self.windows.iter().map(|(id, _)| id.clone()).collect()
    }

    /// Holds another window, parked until it is shown; one it holds already stays as it is.
    pub fn park(
        &mut self,
        id: impl Into<String>,
        window: Entity<WindowView>,
        cx: &mut Context<Frame>,
    ) {
        let id = id.into();
        if self.window(&id).is_some() {
            return;
        }
        window.update(cx, |window, cx| window.set_parked(true, cx));
        self.windows.push((id, window));
    }

    /// Shows the window by `id` in place of the one shown, which is parked; whether it holds one.
    pub fn show(&mut self, id: &str, cx: &mut Context<Frame>) -> bool {
        let Some(at) = self.windows.iter().position(|(one, _)| one == id) else {
            return false;
        };
        if at != self.shown {
            self.windows[self.shown]
                .1
                .update(cx, |window, cx| window.set_parked(true, cx));
            self.shown = at;
            self.windows[at]
                .1
                .update(cx, |window, cx| window.set_parked(false, cx));
            cx.notify();
        }
        true
    }

    /// Puts `view` in the place of the window by `id`, shown where it was, as a page read again takes its own's.
    #[cfg(feature = "test-hooks")]
    pub fn replace(&mut self, id: &str, view: Entity<WindowView>, cx: &mut Context<Frame>) {
        if let Some((_, held)) = self.windows.iter_mut().find(|(one, _)| one == id) {
            *held = view;
            cx.notify();
        }
    }

    /// Draws a window it holds parked, for a spec to read what it would show, until it is given back the one it had: the
    /// window stays parked, and so does what it does.
    #[cfg(feature = "test-hooks")]
    pub fn draw_instead(&mut self, id: &str, cx: &mut Context<Frame>) -> Option<String> {
        let at = self.windows.iter().position(|(one, _)| one == id)?;
        let before = self.shown_id().to_owned();
        self.shown = at;
        cx.notify();
        Some(before)
    }

    /// Shows `view` over the window shown, in place of what showed there; none takes it away.
    pub fn show_over(&mut self, view: Option<AnyView>, cx: &mut Context<Frame>) {
        self.over = view;
        cx.notify();
    }

    /// Whether something shows over the window.
    pub fn is_over(&self) -> bool {
        self.over.is_some()
    }

    /// Lets go of a window it holds, but the one shown: what it keeps goes with it.
    pub fn close(&mut self, id: &str) -> Option<Entity<WindowView>> {
        let at = self.windows.iter().position(|(one, _)| one == id)?;
        if at == self.shown {
            return None;
        }
        if at < self.shown {
            self.shown -= 1;
        }
        Some(self.windows.remove(at).1)
    }
}

impl Render for Frame {
    fn render(&mut self, _: &mut Window, _: &mut Context<Frame>) -> impl IntoElement {
        div()
            .size_full()
            .child(self.shown().clone())
            .children(self.over.clone())
    }
}
