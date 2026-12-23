//! What a bar's empty stretches do for the window (`-webkit-app-region: drag`, with `no-drag` on what is pressed in it):
//! dragged, they move it, and a double-click maximizes or restores it, as its desktop has a title bar do.
//!
//! What was pressed is told by the focus: a button, a tab or a field takes it as it is pressed, which GPUI marks the
//! press by; a press nothing took is the bar's own.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    App, Div, ElementId, Global, InteractiveElement as _, MouseButton, Stateful, Window,
    WindowControlArea,
};

/// What a double-click on a bar does here, where the desktop says otherwise than maximizing the window. A Mac's own
/// setting is asked as it happens.
#[derive(Clone, Copy, Debug)]
pub struct BarDoubleClick {
    pub maximizes: bool,
    /// Maximizes the window, or restores it, as the bar's own button does.
    pub toggle: fn(&mut Window),
}

impl Global for BarDoubleClick {}

/// Has a bar, `id` its own, move its window.
pub fn drags(
    bar: Stateful<Div>,
    id: &ElementId,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let pressed = window
        .use_keyed_state((id.clone(), "drag"), cx, |_, _| Rc::new(Cell::new(false)))
        .read(cx)
        .clone();
    let (moves, lets_go) = (pressed.clone(), pressed.clone());
    bar
        // Windows moves it itself, with its snapping and its menu, wherever the press isn't taken below.
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            pressed.set(false);
            if window.default_prevented() {
                // Something in the bar was pressed: Windows is told it isn't the bar.
                cx.stop_propagation();
            } else if cfg!(windows) {
            } else if event.click_count == 2 {
                if cfg!(target_os = "macos") {
                    window.titlebar_double_click();
                } else {
                    match cx.try_global::<BarDoubleClick>().copied() {
                        Some(on) if on.maximizes => (on.toggle)(window),
                        Some(_) => {}
                        None => window.zoom_window(),
                    }
                }
            } else {
                pressed.set(true);
            }
        })
        .on_mouse_move(move |event, window, _| {
            // The window follows the pointer from here, and says nothing of its going up.
            if moves.take() && event.pressed_button == Some(MouseButton::Left) {
                window.start_window_move();
            }
        })
        .on_mouse_up(MouseButton::Left, move |_, _, _| lets_go.set(false))
}
