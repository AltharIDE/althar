//! What this area's tests draw in: a window of GPUI's test app with the kit's theme, showing what a test's closure
//! makes, as the web kit's tests render a component into a page. Its parts' nodes are read as the gallery reads them
//! (`althar_kit::observe`, which the dev-dependency builds with `test-support`).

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
#[allow(dead_code)]
pub(crate) fn app() -> TestAppContext {
    let app = TestAppContext::build(TestDispatcher::new(0), None);
    app.update(|cx| {
        althar_kit::fonts::load(cx);
        gpui_kit::base::init(cx);
        Theme::set(Appearance::Light, cx);
    });
    app
}

/// A window showing what `draw` makes, 16 px in from its top-left corner, drawn once.
#[allow(dead_code)]
pub(crate) fn open(
    app: &mut TestAppContext,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    let (_, cx) = app.add_window_view(|_, _| Harness {
        draw: Box::new(draw),
    });
    // As the viewer's readers answer a frame after they are asked.
    frame(cx);
    frame(cx);
    cx
}

/// Draws the window's next frame, as the gallery does, after what its last asked for.
#[allow(dead_code)]
pub(crate) fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        althar_kit::observe::begin_frame(window);
        window.simulate_next_frame(cx);
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

/// Steps the test's clock, and draws the frame there.
#[allow(dead_code)]
pub(crate) fn after(by: Duration, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(by);
    cx.run_until_parked();
    frame(cx);
}

/// A press at `at`, down and up, and the frame after it.
#[allow(dead_code)]
pub(crate) fn click(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_click(at, Modifiers::none());
    frame(cx);
}

/// Keys pressed and let go, as `"tab"`, `"enter space"`, each with the frame after it. GPUI's own
/// `simulate_keystrokes` only presses them, and a button is pressed by Enter or Space as it is let go.
#[allow(dead_code)]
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
#[allow(dead_code)]
pub(crate) fn inside(dx: f32, dy: f32) -> Point<Pixels> {
    point(px(16. + dx), px(16. + dy))
}

/// A counter a handler bumps.
#[derive(Clone, Default)]
#[allow(dead_code)]
pub(crate) struct Count(Rc<Cell<usize>>);

impl Count {
    #[allow(dead_code)]
    pub(crate) fn bump(&self) {
        self.0.set(self.0.get() + 1);
    }

    #[allow(dead_code)]
    pub(crate) fn get(&self) -> usize {
        self.0.get()
    }
}

/// The nodes the last frame drew with a role, as the gallery reads them.
#[allow(dead_code)]
pub(crate) fn nodes(cx: &mut VisualTestContext) -> Vec<althar_kit::observe::Node> {
    cx.update(|window, _| althar_kit::observe::nodes(window))
}

/// Every line of text the window paints, as the last frame drew them.
#[allow(dead_code)]
pub(crate) fn painted(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, _| window.keep_painted_text(true));
    frame(cx);
    cx.update(|window, _| {
        althar_kit::observe::painted_text(window)
            .into_iter()
            .map(|line| line.text.to_string())
            .collect()
    })
}

/// Whether the window paints this text, whole or as a line's part.
#[allow(dead_code)]
pub(crate) fn says(cx: &mut VisualTestContext, text: &str) -> bool {
    painted(cx).iter().any(|line| line.contains(text))
}

/// The node with this role and name, as the last frame drew it.
#[allow(dead_code)]
pub(crate) fn find(
    cx: &mut VisualTestContext,
    role: gpui_kit::Role,
    name: &str,
) -> Option<althar_kit::observe::Node> {
    nodes(cx)
        .into_iter()
        .find(|node| node.node.role() == role && node.node.label() == Some(name))
}

/// The nodes with this role.
#[allow(dead_code)]
pub(crate) fn all(
    cx: &mut VisualTestContext,
    role: gpui_kit::Role,
) -> Vec<althar_kit::observe::Node> {
    nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == role)
        .collect()
}

/// Presses the node with this role and name at its middle: whether there was one.
#[allow(dead_code)]
pub(crate) fn press(cx: &mut VisualTestContext, role: gpui_kit::Role, name: &str) -> bool {
    let Some(node) = find(cx, role, name) else {
        return false;
    };
    let middle = point(
        node.bounds.origin.x + node.bounds.size.width / 2.,
        node.bounds.origin.y + node.bounds.size.height / 2.,
    );
    click(middle, cx);
    cx.run_until_parked();
    frame(cx);
    true
}

/// A box the viewer is shown in, as the side panel gives it.
#[allow(dead_code)]
pub(crate) fn room(child: gpui_kit::AnyElement) -> gpui_kit::AnyElement {
    use gpui_kit::{ParentElement as _, Styled as _};
    div()
        .w(px(640.))
        .h(px(600.))
        .flex()
        .flex_col()
        .child(child)
        .into_any_element()
}
