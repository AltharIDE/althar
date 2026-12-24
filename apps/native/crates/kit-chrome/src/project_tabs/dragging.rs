//! Dragging a tab along the bar: where each tab is drawn, and the window's moves and release, which the drag follows.

use std::rc::Rc;

use althar_kit::motion::reorder::Reorder;
use gpui_kit::{Entity, IntoElement, Pixels, SharedString, Styled, canvas};

use super::OnReorder;

/// Where each project's tab was last drawn, by its id.
pub(super) type Places =
    Rc<std::cell::RefCell<std::collections::HashMap<SharedString, gpui_kit::Bounds<Pixels>>>>;

/// An absolutely placed, empty box over a tab that says where it is drawn, for a press to measure the tabs by.
pub(super) fn placed(places: Places, id: SharedString) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, _, _| {
            places.borrow_mut().insert(id.clone(), bounds);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// What follows a drag once a tab is pressed, heard from the window wherever the pointer is: its moves, and its
/// release, which gives the new order where the tab moved. (Escape is the pressed tab's own key: it has the focus.)
pub(super) fn follows(drag: Entity<Reorder>, on_reorder: OnReorder) -> impl IntoElement {
    use althar_kit::motion::reorder::{Moved, Release};
    use gpui_kit::{DispatchPhase, MouseButton, MouseMoveEvent, MouseUpEvent};
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let moves = drag.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let held = event.pressed_button == Some(MouseButton::Left);
                let moved = moves.update(cx, |drag, _| drag.moved(event.position.x.into(), held));
                if moved != Moved::Nothing {
                    window.refresh();
                }
            });
            let (lets_go, on) = (drag.clone(), on_reorder.clone());
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                // Before the click the release ends reaches the tab, which asks whether it ended a drag.
                if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                    return;
                }
                let reduced = cx.reduce_motion();
                match lets_go.update(cx, |drag, _| drag.release(true, reduced)) {
                    Release::Nothing | Release::Click => return,
                    Release::Landed(Some(landing)) => on(landing.id, landing.before, window, cx),
                    // The bar asks for no settling (`settle` is 0): the order is given at once.
                    Release::Landed(None) | Release::Settling(_) => {}
                }
                // The tick after: a drag let go off its tab sent it no click to swallow.
                let ticked = lets_go.clone();
                window.on_next_frame(move |_, cx| ticked.update(cx, |drag, _| drag.ticked()));
                window.refresh();
            });
        },
    )
    .absolute()
    .size_0()
}
