//! What the kits' tests draw in: a window of GPUI's test app with the kit's theme, showing what a test's closure makes,
//! as the web kit's tests render a component into a page. The window is opened as the app opens its own
//! (`gpui_kit::open_window`): gpui-base set up, and the view inside its `Root`, which binds Tab and Shift-Tab to its
//! own moves of focus, so a test presses keys as a person does in the app. Its parts' nodes are read as the gallery reads
//! them ([`crate::observe`]), so the kit's own are run with `--features test-support`; an area's tests build the kit with
//! it, and add what is theirs in a `harness.rs` of their own.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke,
    Modifiers, ParentElement, Pixels, Point, Render, Role, Styled, TestAppContext, TestDispatcher,
    VisualTestContext, Window, div, point, px,
};

use crate::{ActiveTheme, Appearance, Theme, text::Typed};

type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct Harness {
    draw: Draw,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A draw that changes what it drew from is followed by another before `frame` returns: the last is the one read.
        #[cfg(feature = "test-support")]
        crate::observe::begin_frame(window);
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
pub fn app() -> TestAppContext {
    let app = TestAppContext::build(TestDispatcher::new(0), None);
    app.update(|cx| {
        gpui_kit::base::init(cx);
        crate::fonts::load(cx);
        Theme::set(Appearance::Light, cx);
    });
    app
}

/// A window showing what `draw` makes, 16 px in from its top-left corner, drawn once.
pub fn open(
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

/// Draws the window's next frame, as the gallery does, after what its last asked for: once that is done, and what it told of
/// is heard, so the frame drawn has it.
pub fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
    });
    cx.update(|window, cx| {
        // The lines a window keeps are this frame's alone.
        if window.keeps_painted_text() {
            window.keep_painted_text(true);
        }
        #[cfg(feature = "test-support")]
        crate::observe::begin_frame(window);
        window.refresh();
        window.draw(cx).clear(cx);
        window.advance_scene(cx);
    });
}

/// Draws the next frame with its lines of text kept, as every one after it: `observe::painted_text` reads them. A window
/// read so is one assistive technology reads, which draws some things otherwise.
pub fn read(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.keep_painted_text(true));
    frame(cx);
}

/// Steps the test's clock, and draws the frame there.
pub fn after(by: Duration, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(by);
    cx.run_until_parked();
    frame(cx);
}

/// A press at `at`, down and up, and the frame after it.
pub fn click(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_click(at, Modifiers::none());
    frame(cx);
}

/// Keys pressed and let go, as `"tab"`, `"enter space"`, each with the frame after it. GPUI's own
/// `simulate_keystrokes` only presses them, and a button is pressed by Enter or Space as it is let go.
pub fn keys(keys: &str, cx: &mut VisualTestContext) {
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

/// Words typed into what has focus, a character at a time, each with the frame after it.
pub fn typed(words: &str, cx: &mut VisualTestContext) {
    for letter in words.chars() {
        let key = match letter {
            ' ' => "space".to_string(),
            letter => letter.to_string(),
        };
        cx.simulate_keystrokes(&key);
        frame(cx);
    }
}

/// A point 16 px in, plus `dx` and `dy`: where the first part drawn sits.
pub fn inside(dx: f32, dy: f32) -> Point<Pixels> {
    point(px(16. + dx), px(16. + dy))
}

/// A counter a handler bumps.
#[derive(Clone, Default)]
pub struct Count(Rc<Cell<usize>>);

impl Count {
    pub fn bump(&self) {
        self.0.set(self.0.get() + 1);
    }

    pub fn get(&self) -> usize {
        self.0.get()
    }
}

/// The nodes the last frame drew with a role, as the gallery reads them.
#[cfg(feature = "test-support")]
pub fn nodes(cx: &mut VisualTestContext) -> Vec<crate::observe::Node> {
    cx.update(|window, _| crate::observe::nodes(window))
}

/// The node named `name` with the role `role`, as last drawn.
#[cfg(feature = "test-support")]
pub fn node(cx: &mut VisualTestContext, role: Role, name: &str) -> crate::observe::Node {
    let nodes = nodes(cx);
    let found = nodes
        .iter()
        .find(|node| node.node.role() == role && node.node.label() == Some(name));
    found.cloned().unwrap_or_else(|| {
        let named = nodes
            .iter()
            .map(|node| (node.node.role(), node.node.label()));
        panic!(
            "no {role:?} named {name:?} among {:?}",
            named.collect::<Vec<_>>()
        )
    })
}

/// The middle of a node, where a press lands on it.
#[cfg(feature = "test-support")]
pub fn middle(node: &crate::observe::Node) -> Point<Pixels> {
    node.bounds.center()
}
