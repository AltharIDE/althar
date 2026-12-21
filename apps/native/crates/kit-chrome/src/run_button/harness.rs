//! What the task group's tests draw in (`run_button`, `task_menu`, `task_waits`, `task_header`, `task_parts`): a window
//! of GPUI's test app with the kit's theme, showing what a test's closure makes, as the web kit's tests render a
//! component into a page; its parts' nodes read as the gallery reads them. The kit's own harness is the kit's alone.

use std::{cell::RefCell, rc::Rc, time::Duration};

use althar_kit::{ActiveTheme, Appearance, Theme, text::Typed};
use gpui_kit::{
    AnyElement, App, Context, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    ParentElement, Pixels, Point, Render, Styled, TestAppContext, TestDispatcher,
    VisualTestContext, Window, div, px,
};

type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct Harness {
    draw: Draw,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        div()
            .size_full()
            .p(px(16.))
            .root_type(&theme)
            .flex()
            .items_start()
            .child((self.draw)(window, cx))
    }
}

/// A test app with the kit's theme put in place.
pub(crate) fn app() -> TestAppContext {
    let app = TestAppContext::build(TestDispatcher::new(0), None);
    app.update(|cx| {
        althar_kit::fonts::load(cx);
        Theme::set(Appearance::Light, cx);
    });
    app
}

/// A window showing what `draw` makes, 16 px in from its top-left corner, drawn and settled.
pub(crate) fn open(
    app: &mut TestAppContext,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    let (_, cx) = app.add_window_view(|_, _| Harness {
        draw: Box::new(draw),
    });
    frame(cx);
    settle(cx);
    cx
}

/// Draws the window's next frame, as the gallery does, after what its last asked for.
pub(crate) fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        althar_kit::observe::begin_frame(window);
        window.keep_painted_text(true);
        window.simulate_next_frame(cx);
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

/// Lets what a frame put off run (focus moving as an overlay opens), and draws again.
pub(crate) fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        frame(cx);
    }
    cx.executor().advance_clock(Duration::from_millis(1000));
    cx.run_until_parked();
    frame(cx);
}

/// Keys pressed and let go, as `"tab"`, `"enter space"`, each with the frame after it.
pub(crate) fn keys(keys: &str, cx: &mut VisualTestContext) {
    for key in keys.split_whitespace() {
        let keystroke =
            cx.update(|_, cx| Keystroke::parse_with_os(key, cx.platform_info().os).unwrap());
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke });
        frame(cx);
    }
    settle(cx);
}

/// Words typed where focus is.
pub(crate) fn type_in(words: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(words);
    frame(cx);
    settle(cx);
}

/// The nodes the last frame drew with a role, as the gallery reads them.
pub(crate) fn nodes(cx: &mut VisualTestContext) -> Vec<althar_kit::observe::Node> {
    cx.update(|window, _| althar_kit::observe::nodes(window))
}

/// The node with `role` named `name`, which the test expects.
pub(crate) fn node(
    cx: &mut VisualTestContext,
    role: gpui_kit::Role,
    name: &str,
) -> althar_kit::observe::Node {
    let nodes = nodes(cx);
    nodes
        .iter()
        .find(|node| node.node.role() == role && node.node.label() == Some(name))
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "no {role:?} named {name:?} among {:?}",
                nodes
                    .iter()
                    .map(|node| (node.node.role(), node.node.label().map(str::to_owned)))
                    .collect::<Vec<_>>()
            )
        })
}

/// Whether a node with `role` named `name` was drawn.
pub(crate) fn has(cx: &mut VisualTestContext, role: gpui_kit::Role, name: &str) -> bool {
    nodes(cx)
        .iter()
        .any(|node| node.node.role() == role && node.node.label() == Some(name))
}

/// The middle of a node's box.
pub(crate) fn middle(node: &althar_kit::observe::Node) -> Point<Pixels> {
    node.bounds.center()
}

/// Presses the node with `role` named `name`: down and up in its middle, and the frames after.
pub(crate) fn press(cx: &mut VisualTestContext, role: gpui_kit::Role, name: &str) {
    let at = middle(&node(cx, role, name));
    cx.simulate_click(at, Modifiers::none());
    frame(cx);
    settle(cx);
}

/// The lines of text the last frame painted, in order.
pub(crate) fn texts(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, _| {
        althar_kit::observe::painted_text(window)
            .into_iter()
            .map(|line| line.text.to_string())
            .collect()
    })
}

/// What a handler was called with, in order.
#[derive(Clone, Default)]
pub(crate) struct Calls(Rc<RefCell<Vec<String>>>);

impl Calls {
    pub(crate) fn push(&self, call: impl Into<String>) {
        self.0.borrow_mut().push(call.into());
    }

    pub(crate) fn get(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}
