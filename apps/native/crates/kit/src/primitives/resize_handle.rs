//! `primitives/ResizeHandle`: the edge of a column, to drag it wider or narrower: the hairline between two panes, with
//! room to catch it. It sits over its column's edge, so the column must be `relative`. The arrow keys move it a step,
//! Home and End to its narrowest and widest, and a double click puts it back. The width is the consumer's: `on_change`
//! follows the drag, and `on_commit` says where it ended (the pointer let go, a key moved it), once a move.
//! `on_resizing` says when the pointer starts dragging it and when it stops, the handle gone mid-drag included.

use std::rc::Rc;

use althar_tokens as tokens;
use gpui_kit::{
    App, CursorStyle, DispatchPhase, ElementId, Entity, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, canvas, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::primitives::handlers::Then;
use crate::{
    ActiveTheme,
    control::{Pointer, eased, focus_handle},
    forced::{self, Kind},
    observe::Observe,
    theme::colour,
};

/// Which edge of its column it is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Edge {
    Start,
    /// The end: it widens the column to the right.
    #[default]
    End,
}

/// What a story's JSON gives a handle, beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResizeHandleProps {
    /// The column's width now, in px.
    pub value: f32,
    pub min: f32,
    pub max: f32,
    /// What it resizes, as its name: Width of the conversation.
    pub label: SharedString,
    pub edge: Edge,
    /// How far an arrow key moves it, in px.
    pub step: f32,
}

impl Default for ResizeHandleProps {
    fn default() -> ResizeHandleProps {
        ResizeHandleProps {
            value: 0.,
            min: 0.,
            max: 0.,
            label: SharedString::default(),
            edge: Edge::End,
            step: 16.,
        }
    }
}

/// `width`, kept between `min` and `max` and rounded to a whole px.
pub fn clamp(width: f32, min: f32, max: f32) -> f32 {
    width.max(min).min(min.max(max)).round()
}

type OnWidth = Rc<dyn Fn(f32, &mut Window, &mut App)>;
/// Told with the app alone, so it can be told as the handle goes.
type OnResizing = Rc<dyn Fn(bool, &mut App)>;

/// The edge of a column: `ResizeHandle::new("chat-width", props).on_change(…)`.
#[derive(IntoElement)]
pub struct ResizeHandle {
    id: ElementId,
    props: ResizeHandleProps,
    on_change: Option<OnWidth>,
    on_commit: Option<OnWidth>,
    on_reset: Option<Then>,
    on_resizing: Option<OnResizing>,
    style: StyleRefinement,
}

impl ResizeHandle {
    pub fn new(id: impl Into<ElementId>, props: ResizeHandleProps) -> ResizeHandle {
        ResizeHandle {
            id: id.into(),
            props,
            on_change: None,
            on_commit: None,
            on_reset: None,
            on_resizing: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn on_change(mut self, on: impl Fn(f32, &mut Window, &mut App) + 'static) -> ResizeHandle {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// Where a move ended, once: keep the width here, not on every change.
    pub fn on_commit(mut self, on: impl Fn(f32, &mut Window, &mut App) + 'static) -> ResizeHandle {
        self.on_commit = Some(Rc::new(on));
        self
    }

    /// Puts the width back, on a double click; without it, a double click does nothing.
    pub fn on_reset(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ResizeHandle {
        self.on_reset = Some(Rc::new(on));
        self
    }

    /// The pointer started dragging it (true), and stopped: let go, or the handle gone mid-drag (false).
    pub fn on_resizing(mut self, on: impl Fn(bool, &mut App) + 'static) -> ResizeHandle {
        self.on_resizing = Some(Rc::new(on));
        self
    }
}

impl Styled for ResizeHandle {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A drag under way: where the pointer went down, the width then, and the width now.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    x: Pixels,
    width: f32,
    at: f32,
}

/// What the handle keeps: the drag, and whom to tell it ended as it goes.
#[derive(Default)]
struct Kept {
    drag: Option<Drag>,
    said: Option<OnResizing>,
}

impl RenderOnce for ResizeHandle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let props = self.props;
        let theme = cx.theme().tokens;
        let kept: Entity<Kept> = window.use_keyed_state((id.clone(), "drag"), cx, |_, cx| {
            // Gone mid-drag, what it marked isn't left marked.
            cx.on_release(|kept: &mut Kept, cx| {
                if kept.drag.is_some()
                    && let Some(said) = kept.said.clone()
                {
                    said(false, cx);
                }
            })
            .detach();
            Kept::default()
        });
        kept.update(cx, |kept, _| kept.said = self.on_resizing.clone());
        let focus = focus_handle(&id, window, cx).tab_stop(true);
        let forced = forced::take(Kind::new("div").role("separator"));
        let pointer = Pointer::read(&id, &focus, forced, window, cx);
        let dragging = kept.read(cx).drag.is_some();
        let line = match (
            pointer.focus_visible,
            pointer.hovered || pointer.held || dragging,
        ) {
            (true, _) => colour(theme.signal),
            (false, true) => colour(theme.line_3),
            (false, false) => colour(tokens::Rgba::TRANSPARENT),
        };
        let line = eased((id.clone(), "line"), line, window, cx);
        let sign = match props.edge {
            Edge::End => 1.,
            Edge::Start => -1.,
        };
        let (min, max) = (props.min, props.max);

        let down = {
            let (kept, said) = (kept.clone(), self.on_resizing.clone());
            let value = props.value;
            // A press takes focus as well as starting the drag: the web's `preventDefault` on the pointer going down
            // keeps text from being selected, and leaves focus to move.
            move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, _| {
                    kept.drag = Some(Drag {
                        x: event.position.x,
                        width: value,
                        at: value,
                    })
                });
                if let Some(said) = &said {
                    said(true, cx);
                }
                window.refresh();
            }
        };
        let key = {
            let (on_change, on_commit) = (self.on_change.clone(), self.on_commit.clone());
            let (value, step) = (props.value, props.step);
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let to = match event.keystroke.key.as_str() {
                    "left" => value - step * sign,
                    "right" => value + step * sign,
                    "home" => min,
                    "end" => max,
                    _ => return,
                };
                window.prevent_default();
                cx.stop_propagation();
                let width = clamp(to, min, max);
                if let Some(on) = &on_change {
                    on(width, window, cx);
                }
                if let Some(on) = &on_commit {
                    on(width, window, cx);
                }
            }
        };
        // While it is dragged, the pointer anywhere moves it and letting go anywhere ends it, as under pointer capture.
        // Heard on every frame, so a move made before the press's frame is drawn still moves it; a move with the
        // button up (let go outside the window) ends it as a release does.
        let follow = {
            let (kept, on_change, on_commit, said) = (
                kept.clone(),
                self.on_change.clone(),
                self.on_commit.clone(),
                self.on_resizing.clone(),
            );
            let moving = kept.clone();
            let end = Rc::new(move |window: &mut Window, cx: &mut App| {
                let Some(drag) = kept.update(cx, |kept, _| kept.drag.take()) else {
                    return;
                };
                if let Some(said) = &said {
                    said(false, cx);
                }
                if drag.at != drag.width
                    && let Some(on) = &on_commit
                {
                    on(drag.at, window, cx);
                }
                window.refresh();
            });
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let (on_change, ended) = (on_change.clone(), end.clone());
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let Some(drag) = moving.read(cx).drag else {
                            return;
                        };
                        if event.pressed_button != Some(MouseButton::Left) {
                            return ended(window, cx);
                        }
                        let at = clamp(
                            drag.width + f32::from(event.position.x - drag.x) * sign,
                            min,
                            max,
                        );
                        moving.update(cx, |kept, _| {
                            if let Some(drag) = &mut kept.drag {
                                drag.at = at;
                            }
                        });
                        if let Some(on) = &on_change {
                            on(at, window, cx);
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                            end(window, cx);
                        }
                    });
                },
            )
            .absolute()
            .size_full()
        };

        let mut handle = div()
            .id(id.clone())
            .role(Role::Splitter)
            .aria_orientation(gpui_kit::accesskit::Orientation::Vertical)
            .aria_label(props.label.clone())
            .track_focus(&focus)
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(9.))
            .map(|handle| match props.edge {
                Edge::End => handle.right(px(-5.)),
                Edge::Start => handle.left(px(-5.)),
            })
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(3.))
                    .w(px(3.))
                    .bg(line),
            )
            .child(follow)
            .on_key_down(key)
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                if event.click_count >= 2 {
                    return;
                }
                down(event, window, cx)
            })
            .when_some(self.on_reset.clone(), |handle, reset| {
                handle.on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    if event.click_count == 2 {
                        reset(window, cx);
                    }
                })
            });
        handle = Pointer::track(&id, handle, window, cx);
        handle.style().refine(&self.style);
        // `aria-valuenow`, `-valuemin` and `-valuemax`: attributes Chromium's tree doesn't carry for a separator, so
        // neither does this one's; a play reads them as the web's element has them.
        let number = |value: f32| SharedString::from(format!("{value}"));
        crate::observe::say(crate::observe::Said {
            attrs: vec![
                ("aria-valuenow".into(), number(clamp(props.value, min, max))),
                ("aria-valuemin".into(), number(min)),
                ("aria-valuemax".into(), number(min.max(max))),
            ],
            ..Default::default()
        });
        handle.observe()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{
        Context, IntoElement, Modifiers, MouseButton, ParentElement, Render, Styled,
        VisualTestContext, Window, div, point, prelude::FluentBuilder as _, px,
    };

    use super::{Edge, ResizeHandle, ResizeHandleProps, clamp};

    /// A column 400 wide at x 0, its handle on its end at 400 (395 to 404), drawn with the width it is given.
    struct Column {
        width: Rc<RefCell<f32>>,
        edge: Edge,
        changes: Rc<RefCell<Vec<f32>>>,
        commits: Rc<RefCell<Vec<f32>>>,
        resizing: Rc<RefCell<Vec<bool>>>,
        resets: Rc<RefCell<usize>>,
        shown: Rc<RefCell<bool>>,
    }

    impl Render for Column {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let width = *self.width.borrow();
            let (changes, commits, resizing, resets, set) = (
                self.changes.clone(),
                self.commits.clone(),
                self.resizing.clone(),
                self.resets.clone(),
                self.width.clone(),
            );
            let handle = ResizeHandle::new(
                "handle",
                ResizeHandleProps {
                    value: width,
                    min: 300.,
                    max: 600.,
                    label: "Width of the conversation".into(),
                    edge: self.edge,
                    step: 16.,
                },
            )
            .on_change(move |width, _, _| {
                changes.borrow_mut().push(width);
                *set.borrow_mut() = width;
            })
            .on_commit(move |width, _, _| commits.borrow_mut().push(width))
            .on_resizing(move |on, _| resizing.borrow_mut().push(on))
            .on_reset(move |_, _| *resets.borrow_mut() += 1);
            div().size_full().child(
                div()
                    .relative()
                    .w(px(width))
                    .h(px(300.))
                    .when(*self.shown.borrow(), |column| column.child(handle)),
            )
        }
    }

    struct Seen {
        width: Rc<RefCell<f32>>,
        changes: Rc<RefCell<Vec<f32>>>,
        commits: Rc<RefCell<Vec<f32>>>,
        resizing: Rc<RefCell<Vec<bool>>>,
        resets: Rc<RefCell<usize>>,
        shown: Rc<RefCell<bool>>,
    }

    fn column(edge: Edge) -> (Seen, &'static mut VisualTestContext) {
        // The kit's theme in place, as every part reads it while it draws.
        let app = Box::leak(Box::new(crate::primitives::harness::app()));
        let seen = Seen {
            width: Rc::new(RefCell::new(400.)),
            changes: Rc::default(),
            commits: Rc::default(),
            resizing: Rc::default(),
            resets: Rc::default(),
            shown: Rc::new(RefCell::new(true)),
        };
        let view = Column {
            width: seen.width.clone(),
            edge,
            changes: seen.changes.clone(),
            commits: seen.commits.clone(),
            resizing: seen.resizing.clone(),
            resets: seen.resets.clone(),
            shown: seen.shown.clone(),
        };
        let (_, cx) = app.add_window_view(|_, _| view);
        draw(cx);
        (seen, cx)
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    fn at(x: f32) -> gpui_kit::Point<gpui_kit::Pixels> {
        point(px(x), px(100.))
    }

    #[test]
    fn widths_are_kept_in_bounds_and_whole() {
        assert_eq!(clamp(250., 300., 600.), 300.);
        assert_eq!(clamp(700., 300., 600.), 600.);
        assert_eq!(clamp(420.4, 300., 600.), 420.);
        // A max under the min is the min.
        assert_eq!(clamp(500., 300., 200.), 300.);
    }

    #[test]
    fn a_drag_follows_the_pointer_within_bounds_and_commits_once_where_it_ends() {
        let (seen, cx) = column(Edge::End);
        cx.simulate_mouse_down(at(400.), MouseButton::Left, Modifiers::none());
        draw(cx);
        assert_eq!(*seen.resizing.borrow(), [true]);
        cx.simulate_mouse_move(at(100.), Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_move(at(900.), Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_move(at(420.), Some(MouseButton::Left), Modifiers::none());
        assert_eq!(*seen.changes.borrow(), [300., 600., 420.]);
        assert!(seen.commits.borrow().is_empty());
        cx.simulate_mouse_up(at(420.), MouseButton::Left, Modifiers::none());
        draw(cx);
        assert_eq!(*seen.commits.borrow(), [420.]);
        assert_eq!(*seen.resizing.borrow(), [true, false]);
    }

    /// A move made before the press's frame is drawn moves it; a move with the button up (let go outside the window)
    /// ends the drag where it was.
    #[test]
    fn a_drag_is_heard_at_once_and_ends_when_the_button_is_up() {
        let (seen, cx) = column(Edge::End);
        cx.simulate_mouse_down(at(400.), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(at(420.), Some(MouseButton::Left), Modifiers::none());
        assert_eq!(*seen.changes.borrow(), [420.]);
        draw(cx);
        cx.simulate_mouse_move(at(500.), None, Modifiers::none());
        draw(cx);
        assert_eq!(*seen.commits.borrow(), [420.]);
        assert_eq!(*seen.resizing.borrow(), [true, false]);
        cx.simulate_mouse_move(at(520.), None, Modifiers::none());
        assert_eq!(*seen.changes.borrow(), [420.]);
    }

    #[test]
    fn on_the_start_edge_a_drag_goes_the_other_way() {
        let (seen, cx) = column(Edge::Start);
        // The start edge's handle is at -5 to 4.
        cx.simulate_mouse_down(at(0.), MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.simulate_mouse_move(at(-20.), Some(MouseButton::Left), Modifiers::none());
        assert_eq!(*seen.changes.borrow(), [420.]);
    }

    #[test]
    fn a_drag_that_ends_where_it_began_commits_nothing() {
        let (seen, cx) = column(Edge::End);
        cx.simulate_mouse_down(at(400.), MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.simulate_mouse_move(at(450.), Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_move(at(400.), Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(at(400.), MouseButton::Left, Modifiers::none());
        assert!(seen.commits.borrow().is_empty());
        assert_eq!(*seen.resizing.borrow(), [true, false]);
    }

    #[test]
    fn only_the_main_button_drags_it() {
        let (seen, cx) = column(Edge::End);
        cx.simulate_mouse_down(at(400.), MouseButton::Right, Modifiers::none());
        draw(cx);
        cx.simulate_mouse_move(at(450.), Some(MouseButton::Right), Modifiers::none());
        assert!(seen.changes.borrow().is_empty() && seen.resizing.borrow().is_empty());
    }

    #[test]
    fn gone_mid_drag_it_says_the_drag_stopped() {
        let (seen, cx) = column(Edge::End);
        cx.simulate_mouse_down(at(400.), MouseButton::Left, Modifiers::none());
        draw(cx);
        *seen.shown.borrow_mut() = false;
        draw(cx);
        draw(cx);
        cx.run_until_parked();
        assert_eq!(*seen.resizing.borrow(), [true, false]);
    }

    #[test]
    fn keys_move_it_a_step_or_to_either_end_and_commit_each_move() {
        let (seen, cx) = column(Edge::End);
        cx.simulate_mouse_down(at(400.), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at(400.), MouseButton::Left, Modifiers::none());
        draw(cx);
        for key in ["right", "left", "end", "end", "home", "a"] {
            cx.simulate_keystrokes(key);
            draw(cx);
        }
        assert_eq!(*seen.commits.borrow(), [416., 400., 600., 600., 300.]);
    }

    #[test]
    fn on_the_start_edge_the_left_arrow_widens_it() {
        let (seen, cx) = column(Edge::Start);
        cx.simulate_mouse_down(at(0.), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at(0.), MouseButton::Left, Modifiers::none());
        draw(cx);
        cx.simulate_keystrokes("left");
        assert_eq!(*seen.commits.borrow(), [416.]);
    }

    #[test]
    fn a_double_click_puts_it_back() {
        let (seen, cx) = column(Edge::End);
        cx.simulate_click(at(400.), Modifiers::none());
        draw(cx);
        cx.simulate_event(gpui_kit::MouseDownEvent {
            position: at(400.),
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_event(gpui_kit::MouseUpEvent {
            position: at(400.),
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count: 2,
        });
        assert_eq!(*seen.resets.borrow(), 1);
    }
}
