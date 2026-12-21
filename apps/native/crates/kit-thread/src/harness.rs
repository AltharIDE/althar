//! What this area's window tests draw in: a window of GPUI's test app with the kit's theme, showing what a test's
//! closure makes 16 px in, as the web kit's tests render a component into a page. Its parts' nodes and the words a
//! frame painted are read as the gallery reads them (`althar_kit::observe`, which the dev-dependency builds with
//! `test-support`), and a test presses and types as a person does.

use std::time::Duration;

use althar_kit::{ActiveTheme as _, Appearance, Theme, observe::Node, text::Typed as _};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke,
    Modifiers, ParentElement as _, Render, Role, Styled as _, TestAppContext, TestDispatcher,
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

/// A test app with gpui-base set up and the kit's theme put in place, as the app's are.
pub(crate) fn app() -> TestAppContext {
    let app = TestAppContext::build(TestDispatcher::new(0), None);
    app.update(|cx| {
        gpui_kit::base::init(cx);
        althar_kit::fonts::load(cx);
        Theme::set(Appearance::Light, cx);
    });
    app
}

/// A window showing what `draw` makes, drawn once.
pub(crate) fn open(
    app: &mut TestAppContext,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    let (_, cx) = app.add_window_view(|window, cx| {
        let view = cx.new(|_| Harness {
            draw: Box::new(draw),
        });
        gpui_kit::base::Root::new(view, window, cx)
    });
    frame(cx);
    cx
}

/// Draws the window's next frame, as the gallery does.
pub(crate) fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        althar_kit::observe::begin_frame(window);
        window.keep_painted_text(true);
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

/// The nodes the last frame drew with a role, as the gallery reads them.
pub(crate) fn nodes(cx: &mut VisualTestContext) -> Vec<Node> {
    cx.update(|window, _| althar_kit::observe::nodes(window))
}

/// The parts with the role `role` named `name`, in the order they were drawn.
pub(crate) fn all(role: Role, name: &str, cx: &mut VisualTestContext) -> Vec<Node> {
    nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == role && node.node.label() == Some(name))
        .collect()
}

pub(crate) fn find(role: Role, name: &str, cx: &mut VisualTestContext) -> Option<Node> {
    all(role, name, cx).into_iter().next()
}

pub(crate) fn node(role: Role, name: &str, cx: &mut VisualTestContext) -> Node {
    find(role, name, cx).unwrap_or_else(|| panic!("no {role:?} named {name:?}"))
}

/// A press on `node`, down and up, and the frames after it: what it opens has been placed and has settled.
pub(crate) fn press_on(node: &Node, cx: &mut VisualTestContext) {
    cx.simulate_click(node.bounds.center(), Modifiers::none());
    frame(cx);
    after(Duration::from_millis(400), cx);
}

/// A press on the first part with the role `role` named `name`.
pub(crate) fn press(role: Role, name: &str, cx: &mut VisualTestContext) {
    let node = node(role, name, cx);
    press_on(&node, cx);
}

/// A key pressed and let go, as `"escape"` or `"enter"`.
pub(crate) fn key(key: &str, cx: &mut VisualTestContext) {
    let keystroke =
        cx.update(|_, cx| Keystroke::parse_with_os(key, cx.platform_info().os).unwrap());
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frame(cx);
    after(Duration::from_millis(400), cx);
}

/// Words typed where focus is, a character at a time.
pub(crate) fn type_words(words: &str, cx: &mut VisualTestContext) {
    for letter in words.chars() {
        let key = match letter {
            ' ' => "space".to_string(),
            letter => letter.to_string(),
        };
        cx.simulate_keystrokes(&key);
        frame(cx);
    }
}

/// Whether the last frame painted a line that has `words`.
pub(crate) fn says(words: &str, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| {
        althar_kit::observe::painted_text(window)
            .into_iter()
            .any(|line| line.text.contains(words))
    })
}

/// The words painted inside `node`, its lines put end to end as a page's `textContent` has them.
pub(crate) fn text_of(node: &Node, cx: &mut VisualTestContext) -> String {
    cx.update(|window, _| {
        althar_kit::observe::painted_text(window)[node.lines.clone()]
            .iter()
            .map(|line| line.text.to_string())
            .collect()
    })
}

/// Every word the last frame painted, its lines joined by a space: what `says` can't find where a sentence wraps.
pub(crate) fn page(cx: &mut VisualTestContext) -> String {
    cx.update(|window, _| {
        althar_kit::observe::painted_text(window)
            .iter()
            .map(|line| line.text.to_string())
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// The parts with the role `role`, whatever their names, in the order they were drawn.
pub(crate) fn with_role(role: Role, cx: &mut VisualTestContext) -> Vec<Node> {
    nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == role)
        .collect()
}

/// What the kit's CSS engine said `node`'s attribute `name` is, as `aria-busy`.
pub(crate) fn attr(node: &Node, name: &str) -> Option<String> {
    node.said.as_ref().and_then(|said| {
        said.attrs
            .iter()
            .find(|(key, _)| key.as_ref() == name)
            .map(|(_, value)| value.to_string())
    })
}

/// Every word the last frame painted, its lines put end to end, as a page's `textContent` has them.
pub(crate) fn content(cx: &mut VisualTestContext) -> String {
    cx.update(|window, _| {
        althar_kit::observe::painted_text(window)
            .iter()
            .map(|line| line.text.to_string())
            .collect()
    })
}

/// A key still held down, as it repeats: its press again, with no letting go.
pub(crate) fn held_key(key: &str, cx: &mut VisualTestContext) {
    let keystroke =
        cx.update(|_, cx| Keystroke::parse_with_os(key, cx.platform_info().os).unwrap());
    cx.simulate_event(KeyDownEvent {
        keystroke,
        is_held: true,
        prefer_character_input: false,
    });
    frame(cx);
    after(Duration::from_millis(400), cx);
}

/// Whether what has focus was drawn in the last frame: focus left with a part that has gone is on nothing.
pub(crate) fn focus_drawn(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        window
            .focused(cx)
            .is_some_and(|focus| focus.is_rendered(window))
    })
}
