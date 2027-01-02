//! What opens a task: read ahead as the person reaches for it, by the pointer resting on it or pressing it, or the keys'
//! focus coming into it (the renderer's `opens`, `data/intent.ts`). [`opens`] goes round the card, row or line that
//! does; it draws nothing of its own and takes no press. The window's view hears it, as the web's document does.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, FocusHandle, Global, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, SharedString, Subscription, Window, WindowId,
};

use super::{Goes, Going};
use crate::navigation::Place;

/// Each window's way and the workspace it shows, by the window, since a part of one may be drawn alone after another
/// window was.
#[derive(Default)]
struct Shows(HashMap<WindowId, (Goes, String)>);

impl Global for Shows {}

/// Says what a window shows, as it is drawn.
pub(crate) fn shows(window: &Window, goes: Goes, workspace: String, cx: &mut App) {
    let id = window.window_handle().window_id();
    cx.default_global::<Shows>().0.insert(id, (goes, workspace));
}

/// `child`, which opens the task of `thread_id`.
pub fn opens(thread_id: &str, child: impl IntoElement) -> AnyElement {
    Opens {
        thread_id: thread_id.to_owned(),
        child: child.into_any_element(),
        tells: None,
    }
    .into_any_element()
}

struct Opens {
    thread_id: String,
    child: AnyElement,
    /// Who hears it, and the place it opens: the window it was drawn in.
    tells: Option<(Goes, Place)>,
}

/// What is kept of one between frames.
struct Kept {
    focus: FocusHandle,
    /// Whether the pointer was on it as it last moved.
    over: Rc<Cell<bool>>,
    _hears: [Subscription; 2],
}

impl Element for Opens {
    type RequestLayoutState = ();
    type PrepaintState = Option<(Hitbox, Rc<Cell<bool>>)>;

    fn id(&self) -> Option<ElementId> {
        Some(SharedString::from(format!("opens-{}", self.thread_id)).into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let id = window.window_handle().window_id();
        let shown = (cx.try_global::<Shows>()).and_then(|shows| shows.0.get(&id));
        self.tells = shown.map(|(goes, workspace)| {
            let place = Place::thread(self.thread_id.clone());
            (goes.clone(), place.in_workspace(workspace.clone()))
        });
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(Hitbox, Rc<Cell<bool>>)> {
        let over = id.zip(self.tells.clone()).map(|(id, (goes, place))| {
            // Not a stop of the keys' own: it says when the focus is on anything in it.
            let (focus, over) = window.with_element_state(id, |kept: Option<Kept>, window| {
                let kept = kept.unwrap_or_else(|| {
                    let focus = cx.focus_handle();
                    let (came, came_to) = (goes.clone(), place.clone());
                    let (left, left_from) = (goes, place);
                    Kept {
                        _hears: [
                            window.on_focus_in(&focus, cx, move |_, cx| {
                                came.tell(Going::Focused(came_to.clone()), cx)
                            }),
                            window.on_focus_out(&focus, cx, move |_, _, cx| {
                                left.tell(Going::FocusLeft(left_from.clone()), cx)
                            }),
                        ],
                        focus,
                        over: Rc::default(),
                    }
                });
                ((kept.focus.clone(), kept.over.clone()), kept)
            });
            window.set_focus_handle(&focus, cx);
            over
        });
        self.child.prepaint(window, cx);
        // Over what is in it, which would keep the pointer to itself (a button), and lets it through.
        over.map(|over| (window.insert_hitbox(bounds, HitboxBehavior::Normal), over))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        laid: &mut Option<(Hitbox, Rc<Cell<bool>>)>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let (Some((hitbox, was)), Some((goes, place))) = (laid.clone(), self.tells.clone()) {
            let (moves, rests, on) = (goes.clone(), place.clone(), hitbox.clone());
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if !phase.capture() {
                    return;
                }
                let over = on.is_hovered_at(event.position, window);
                if was.replace(over) != over {
                    let to = rests.clone();
                    let going = if over {
                        Going::Rests(to)
                    } else {
                        Going::Left(to)
                    };
                    moves.tell(going, cx);
                }
            });
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.capture()
                    && event.button == MouseButton::Left
                    && hitbox.is_hovered_at(event.position, window)
                {
                    goes.tell(Going::Pressed(place.clone()), cx);
                }
            });
        }
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{
        Context, InteractiveElement as _, Modifiers, MouseButton, ParentElement as _, Render,
        Styled as _, TestAppContext, VisualTestContext, div, point, px, size,
    };

    use super::*;

    /// Two rows, each opening a task by a button of its own.
    struct Rows {
        goes: Goes,
        focus: [FocusHandle; 2],
    }

    impl Render for Rows {
        fn render(
            &mut self,
            window: &mut Window,
            cx: &mut Context<Rows>,
        ) -> impl gpui_kit::IntoElement {
            shows(window, self.goes.clone(), "here".to_owned(), cx);
            div().size_full().children((0..2).map(|at| {
                let button = div()
                    .id(at)
                    .track_focus(&self.focus[at])
                    .occlude()
                    .size_full();
                opens(
                    &format!("th{at}"),
                    div()
                        .w(px(200.))
                        .h(px(40.))
                        .child(button)
                        .into_any_element(),
                )
            }))
        }
    }

    fn drawn(
        cx: &mut TestAppContext,
    ) -> (
        Rc<RefCell<Vec<Going>>>,
        [FocusHandle; 2],
        &mut VisualTestContext,
    ) {
        let said: Rc<RefCell<Vec<Going>>> = Rc::default();
        let hears = said.clone();
        let goes = Goes::new(move |going, _| hears.borrow_mut().push(going));
        let focus = cx.update(|cx| [cx.focus_handle(), cx.focus_handle()]);
        let kept = focus.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Rows { goes, focus });
        cx.simulate_resize(size(px(300.), px(200.)));
        // A window that isn't the active one has no focus to tell of.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        (said, kept, cx)
    }

    fn task(at: usize) -> Place {
        Place::thread(format!("th{at}")).in_workspace("here".to_owned())
    }

    #[gpui_kit::test]
    fn the_pointer_resting_on_what_opens_a_task_leaving_it_and_pressing_it_are_told(
        cx: &mut TestAppContext,
    ) {
        let (said, _, cx) = drawn(cx);
        let none = Modifiers::default();
        cx.simulate_mouse_move(point(px(20.), px(20.)), None, none);
        assert_eq!(said.take(), [Going::Rests(task(0))]);
        // On along it: nothing again.
        cx.simulate_mouse_move(point(px(60.), px(20.)), None, none);
        assert!(said.take().is_empty());
        cx.simulate_mouse_move(point(px(20.), px(60.)), None, none);
        let moved = said.take();
        assert_eq!(moved.len(), 2, "{moved:?}");
        assert!(moved.contains(&Going::Left(task(0))) && moved.contains(&Going::Rests(task(1))));
        cx.simulate_mouse_down(point(px(20.), px(60.)), MouseButton::Left, none);
        // The press is heard before the focus it gives the button.
        assert_eq!(
            said.take(),
            [Going::Pressed(task(1)), Going::Focused(task(1))]
        );
        cx.simulate_mouse_move(point(px(20.), px(150.)), None, none);
        assert_eq!(said.take(), [Going::Left(task(1))]);
    }

    #[gpui_kit::test]
    fn the_keys_coming_to_what_is_in_it_and_leaving_are_told(cx: &mut TestAppContext) {
        let (said, focus, cx) = drawn(cx);
        cx.update(|window, cx| window.focus(&focus[0], cx));
        cx.run_until_parked();
        assert_eq!(said.take(), [Going::Focused(task(0))]);
        cx.update(|window, cx| window.focus(&focus[1], cx));
        cx.run_until_parked();
        let moved = said.take();
        assert!(moved.contains(&Going::FocusLeft(task(0))), "{moved:?}");
        assert!(moved.contains(&Going::Focused(task(1))), "{moved:?}");
    }
}
