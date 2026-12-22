#![allow(dead_code)]
//! What the composer's tests draw in, as the kit's own (`althar_kit`'s `primitives/harness.rs`): a window of GPUI's test
//! app with the kit's theme, showing what a test's closure makes, as the web kit's tests render a component into a
//! page. Its parts' nodes are read as the gallery reads them (`althar_kit::observe`): the crate's tests build the kit
//! with `test-support`.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::{
    AnyElement, App, Context, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    ParentElement, Pixels, Point, Render, Styled, TestAppContext, TestDispatcher,
    VisualTestContext, Window, div, point, px,
};

use althar_kit::{ActiveTheme, Appearance, Theme, text::Typed};

type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct Harness {
    draw: Draw,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A draw that changes what it drew from is followed by another before `frame` returns: the last is the one read.
        althar_kit::observe::begin_frame(window);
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
        gpui_kit::base::init(cx);
        althar_kit::fonts::load(cx);
        Theme::set(Appearance::Light, cx);
    });
    app
}

/// A window showing what `draw` makes, 16 px in from its top-left corner, drawn once.
pub(crate) fn open(
    app: &mut TestAppContext,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    let (_, cx) = app.add_window_view(|_, _| Harness {
        draw: Box::new(draw),
    });
    frame(cx);
    cx
}

/// Draws the window's next frame, as the gallery does, after what its last asked for.
pub(crate) fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.keep_painted_text(true);
        althar_kit::observe::begin_frame(window);
        window.simulate_next_frame(cx);
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

/// Steps the test's clock, and draws the frame there.
pub(crate) fn after(by: Duration, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(by);
    cx.run_until_parked();
    frame(cx);
}

/// A press at `at`, down and up, and the frame after it.
pub(crate) fn click(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_click(at, Modifiers::none());
    frame(cx);
    // What the press showed for the first time may ask for a frame of its own as it is made (a control's tooltip starts
    // following its button), drawn before the record begins again: read the one after, with nothing left to make.
    frame(cx);
}

/// Keys pressed and let go, as `"tab"`, `"enter space"`, each with the frame after it. GPUI's own
/// `simulate_keystrokes` only presses them, and a button is pressed by Enter or Space as it is let go.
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
}

/// A point 16 px in, plus `dx` and `dy`: where the first part drawn sits.
pub(crate) fn inside(dx: f32, dy: f32) -> Point<Pixels> {
    point(px(16. + dx), px(16. + dy))
}

/// A counter a handler bumps.
#[derive(Clone, Default)]
pub(crate) struct Count(Rc<Cell<usize>>);

impl Count {
    pub(crate) fn bump(&self) {
        self.0.set(self.0.get() + 1);
    }

    pub(crate) fn get(&self) -> usize {
        self.0.get()
    }
}

/// The nodes the last frame drew with a role, as the gallery reads them.
pub(crate) fn nodes(cx: &mut VisualTestContext) -> Vec<althar_kit::observe::Node> {
    cx.update(|window, _| althar_kit::observe::nodes(window))
}

/// The lines of text the last frame painted, in the order they were painted.
pub(crate) fn lines(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, _| {
        althar_kit::observe::painted_text(window)
            .into_iter()
            .map(|line| line.text.to_string())
            .collect()
    })
}

/// The words painted inside a node: its lines, joined.
pub(crate) fn words_of(node: &althar_kit::observe::Node, cx: &mut VisualTestContext) -> String {
    let painted = cx.update(|window, _| althar_kit::observe::painted_text(window));
    painted[node.lines.clone()]
        .iter()
        .map(|line| line.text.to_string())
        .collect::<Vec<_>>()
        .join("")
}

/// The nodes of the last frame with the role `role`.
pub(crate) fn with_role(
    role: gpui_kit::accesskit::Role,
    cx: &mut VisualTestContext,
) -> Vec<althar_kit::observe::Node> {
    nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == role)
        .collect()
}

/// The elements the kit's CSS engine drew in the last frame, as the web's elements they stand for: what a web test's
/// `querySelector` finds, each with its classes, its attributes and its inline style.
pub(crate) fn dom(cx: &mut VisualTestContext) -> Vec<althar_kit::observe::Dom> {
    cx.update(|window, _| althar_kit::observe::dom(window))
}

/// Those of the last frame's elements with the class `class`, as its module names it.
pub(crate) fn classed(class: &str, cx: &mut VisualTestContext) -> Vec<althar_kit::observe::Dom> {
    dom(cx)
        .into_iter()
        .filter(|one| one.classes.iter().any(|name| name.as_ref() == class))
        .collect()
}

/// Those of the last frame's elements that carry the attribute `name`.
pub(crate) fn with_attr(name: &str, cx: &mut VisualTestContext) -> Vec<althar_kit::observe::Dom> {
    dom(cx)
        .into_iter()
        .filter(|one| one.attrs.iter().any(|(attr, _)| attr.as_ref() == name))
        .collect()
}

/// The words painted inside an element: its lines, joined.
pub(crate) fn text_of(one: &althar_kit::observe::Dom, cx: &mut VisualTestContext) -> String {
    let painted = cx.update(|window, _| althar_kit::observe::painted_text(window));
    painted[one.lines.clone()]
        .iter()
        .map(|line| line.text.to_string())
        .collect::<Vec<_>>()
        .join("")
}
