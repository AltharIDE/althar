//! `chrome/ChromeButton`: a button in the window's chrome that opens something beside the work, or over it.
//!
//! Knowledge, artifacts, a task's graph: while what it opened is open it says so (`aria-expanded`) and stays lit. In a
//! narrow window it can drop its label and keep only its glyph; the label then shows in a tooltip, and still names it
//! for assistive technology. Its key shows in the tooltip, never as a chip on the bar, as the project's rooms say
//! theirs. Something worth knowing before it opens is a dot on it, said in the tooltip too, and as its description.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    aria::{Aria, AriaExt as _},
    control::{FOCUS_OFFSET, eased, focus_ring},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    motion::{press_scale, scaled},
    observe::Observe,
    primitives::{ClickHandler, Opener, Opening, Placement, Pressable, Tooltip},
    text::{Line, Type, Typed},
    theme::colour,
};
use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, FontFeatures, IntoElement, ParentElement,
    Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

/// `.count`'s type: `font-size: 10.5px; font-weight: 600; line-height: 16px`.
const COUNT_TYPE: Type = Type::new(600., 10.5, Line::Px(16.), althar_kit::fonts::Family::Sans);

/// What a story's JSON gives a chrome button, beside its handler.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChromeButtonProps {
    pub icon: IconName,
    pub label: SharedString,
    /// What it opened is open. A menu or popover it triggers sets this itself.
    pub expanded: Option<bool>,
    /// Only the glyph shows.
    pub compact: bool,
    /// Its shortcut, in its tooltip; the consumer binds it.
    pub kbd: Option<SharedString>,
    /// Something about what it opens worth knowing before it opens: a dot on the button, said under its name in the
    /// tooltip and as its description.
    pub mark: Option<SharedString>,
    /// A small count after the label, such as what waits: it is for the eye, so the button's name must say it too.
    pub count: Option<u32>,
    pub disabled: bool,
}

impl Default for ChromeButtonProps {
    fn default() -> ChromeButtonProps {
        ChromeButtonProps {
            icon: IconName::More,
            label: SharedString::default(),
            expanded: None,
            compact: false,
            kbd: None,
            mark: None,
            count: None,
            disabled: false,
        }
    }
}

/// A button in the window's chrome: `ChromeButton::new("graph", IconName::Branch, "Graph")`. Pressed, it gives to
/// `--scale-press`; its wash and ink ease over `--fast`. Compact, marked or with a key, it has a tooltip below it.
#[derive(IntoElement)]
pub struct ChromeButton {
    id: ElementId,
    props: ChromeButtonProps,
    on_click: Option<ClickHandler>,
    /// `aria-label` given from outside, in place of its own.
    aria_label: Option<SharedString>,
    focus: Option<FocusHandle>,
    /// What an overlay it opens says of it: its tooltip's words while that shows, a menu's `aria-haspopup`.
    opening: Option<Opening>,
    /// Drawn inside its own tooltip, so not wrapped in another.
    tipped: bool,
    /// What the gallery forces on it, taken as it is made.
    forced: Forced,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl ChromeButton {
    pub fn new(
        id: impl Into<ElementId>,
        icon: IconName,
        label: impl Into<SharedString>,
    ) -> ChromeButton {
        ChromeButton::from_props(
            id,
            ChromeButtonProps {
                icon,
                label: label.into(),
                ..ChromeButtonProps::default()
            },
        )
    }

    /// From everything a story's JSON gives it.
    pub fn from_props(id: impl Into<ElementId>, props: ChromeButtonProps) -> ChromeButton {
        let expanded = props.expanded.map(|on| if on { "true" } else { "false" });
        let mut kind = Kind::new("button");
        if props.compact {
            kind = kind.attr("aria-label", &props.label);
        }
        if let Some(expanded) = expanded {
            kind = kind.attr("aria-expanded", expanded);
        }
        ChromeButton {
            id: id.into(),
            forced: forced::take(kind),
            props,
            on_click: None,
            aria_label: None,
            focus: None,
            opening: None,
            tipped: false,
            style: StyleRefinement::default(),
        }
    }

    pub fn expanded(mut self, expanded: bool) -> ChromeButton {
        self.props.expanded = Some(expanded);
        self
    }

    pub fn compact(mut self, compact: bool) -> ChromeButton {
        self.props.compact = compact;
        self
    }

    pub fn kbd(mut self, kbd: impl Into<SharedString>) -> ChromeButton {
        self.props.kbd = Some(kbd.into());
        self
    }

    pub fn mark(mut self, mark: impl Into<SharedString>) -> ChromeButton {
        self.props.mark = Some(mark.into());
        self
    }

    pub fn count(mut self, count: u32) -> ChromeButton {
        self.props.count = Some(count);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> ChromeButton {
        self.props.disabled = disabled;
        self
    }

    /// `aria-label`: its name, where the count it shows must be said with it.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> ChromeButton {
        self.aria_label = Some(label.into());
        self
    }

    /// Focused through the consumer's handle, as a `ref` lets the web focus it.
    pub fn track_focus(mut self, focus: &FocusHandle) -> ChromeButton {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ChromeButton {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Whether it has a tooltip: its words are on it, with nothing more to say, unless it is compact, has a key or is
    /// marked.
    pub fn has_tooltip(&self) -> bool {
        self.props.compact || self.props.kbd.is_some() || self.props.mark.is_some()
    }

    /// Its accessible name: its `aria-label` where it has one (compact, or given), else what it holds, as Chromium
    /// reads it: its label, and the mark kept for screen readers after it.
    pub fn name(&self) -> SharedString {
        if let Some(label) = &self.aria_label {
            return label.clone();
        }
        match (&self.props.mark, self.props.compact) {
            (Some(mark), false) => format!("{} {mark}", self.props.label).into(),
            _ => self.props.label.clone(),
        }
    }

    /// The tooltip's words, as its card is read: the label, and the mark under it.
    fn tip_words(&self) -> SharedString {
        match &self.props.mark {
            Some(mark) => format!("{} {mark}", self.props.label).into(),
            None => self.props.label.clone(),
        }
    }
}

impl Styled for ChromeButton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Inside a tooltip, the button takes the tooltip's focus handle and is described by its words while it shows; the
/// mark, where there is one, describes it in their place, as the button's own `aria-describedby` wins over Radix's.
impl Opener for ChromeButton {
    fn opening(mut self, opening: Opening) -> (AnyElement, bool) {
        // Opened by a menu and then by its own tooltip, as Radix composes two triggers on one button: what the first
        // said stands where the second says nothing, and the first keeps its focus handle, which focus goes back to.
        let opening = match self.opening.take() {
            Some(first) => Opening {
                popup: first.popup.or(opening.popup),
                expanded: first.expanded.or(opening.expanded),
                description: opening.description.or(first.description),
                focus: first.focus,
            },
            None => opening,
        };
        self.focus = Some(opening.focus.clone());
        self.opening = Some(opening);
        (self.into_any_element(), true)
    }
}

impl RenderOnce for ChromeButton {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.has_tooltip() && !self.tipped {
            // Its tooltip, below it: the label (and the mark under it, a line of its own), and the key.
            self.tipped = true;
            let id = self.id.clone();
            let props = self.props.clone();
            let words = self.tip_words();
            let mut tip = Tooltip::new((id, "tip"), self, words).placement(Placement::Below);
            if let Some(mark) = &props.mark {
                let theme = cx.theme().tokens;
                tip = tip.content(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().child(props.label.clone()))
                        .child(div().text_color(colour(theme.t_3)).child(mark.clone())),
                );
            }
            if let Some(kbd) = &props.kbd {
                tip = tip.kbd(kbd.clone());
            }
            return tip.into_any_element();
        }
        self.draw(window, cx)
    }
}

impl ChromeButton {
    fn draw(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let id = self.id.clone();
        let name = self.name();
        let props = self.props;
        let disabled = props.disabled;
        let opening = self.opening;
        // Its own `expanded`, or what opened it says: a menu it triggers sets it itself.
        let expanded_state = props
            .expanded
            .or_else(|| opening.as_ref().and_then(|opening| opening.expanded));
        let expanded = expanded_state == Some(true);
        let description = props.mark.clone().or_else(|| {
            opening
                .as_ref()
                .and_then(|opening| opening.description.clone())
        });
        let (root, pointer) = Pressable {
            disabled,
            on_click: self.on_click.clone(),
            focus: self.focus.clone(),
            expanded: expanded_state,
            description,
            ..Pressable::new(id.clone(), name, self.forced)
        }
        .build(window, cx);
        let theme = cx.theme().tokens;
        let hovered = pointer.hovered && !disabled;
        let held = pointer.held && !disabled;
        // `.button:hover` washes it in `--line` and inks it; `:active` and `[aria-expanded='true']` in `--line-2`.
        let wash = match (held || expanded, hovered) {
            (true, _) => colour(theme.line_2),
            (false, true) => colour(theme.line),
            (false, false) => colour(tokens::Rgba::TRANSPARENT),
        };
        let ink = colour(if hovered || expanded {
            theme.t_1
        } else {
            theme.t_2
        });
        let wash = eased((id.clone(), "background"), wash, window, cx);
        let ink = eased((id.clone(), "color"), ink, window, cx);
        // `:active:not(:disabled, [aria-disabled='true'])`: it gives under the pointer, a little, and comes back.
        let scale = press_scale(id.clone(), held, window, cx);
        // `.button svg`: quieter than the words, and a step up while what it opened is open.
        let glyph_ink = colour(if expanded { theme.t_2 } else { theme.t_3 });

        let mut button = root
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(26.))
            .px(px(9.))
            .rounded(px(tokens::R))
            .text_size(px(12.))
            .whitespace_nowrap()
            .bg(wash)
            .text_color(ink)
            .when(props.compact, |button| {
                button.w(px(26.)).px(px(0.)).justify_center()
            });
        button.style().refine(&self.style);
        let count = props.count.filter(|count| *count > 0);
        let button = button
            .child(
                div()
                    .flex_none()
                    .text_color(glyph_ink)
                    .child(Icon::new(props.icon).size(13.)),
            )
            .when(!props.compact, |button| {
                button.child(div().child(props.label.clone()))
            })
            .when_some(count, |button, count| button.child(count_pill(count, cx)))
            .when(props.mark.is_some(), |button| button.child(mark_dot(cx)))
            .when(pointer.focus_visible, |button| {
                button.child(focus_ring(tokens::R, FOCUS_OFFSET, cx))
            })
            .aria(Aria {
                disabled,
                has_popup: opening.as_ref().and_then(|opening| opening.popup),
                ..Aria::default()
            })
            .observe();
        scaled(button, scale).into_any_element()
    }
}

/// `.count`: the count of what waits, ink on ink, a number and no colour to depend on; for the eye alone.
fn count_pill(count: u32, cx: &App) -> AnyElement {
    let theme = cx.theme().tokens;
    let mut pill = div()
        .flex_none()
        .min_w(px(16.))
        .h(px(16.))
        .px(px(4.))
        .rounded(px(8.))
        .bg(colour(theme.t_1))
        .text_color(colour(theme.paper))
        .type_style(COUNT_TYPE)
        .text_center();
    pill.text_style().font_features = Some(tabular_numbers());
    pill.child(count.to_string()).into_any_element()
}

/// `font-variant-numeric: tabular-nums`, over the root's features.
pub(crate) fn tabular_numbers() -> FontFeatures {
    let mut features: Vec<(String, u32)> = althar_kit::fonts::root_features().0.as_ref().clone();
    features.push(("tnum".into(), 1));
    FontFeatures(std::sync::Arc::new(features))
}

/// `.marked::after`: a dot at its corner, cut out of the bar it sits on (`box-shadow: 0 0 0 1.5px`): the cutout drawn
/// as a disc of its own under the dot, since GPUI rounds a spread shadow with the dot's own corners, not its grown ones.
fn mark_dot(cx: &App) -> AnyElement {
    let theme = cx.theme().tokens;
    div()
        .absolute()
        .top(px(4.))
        .right(px(4.))
        .size(px(5.))
        .child(
            div()
                .absolute()
                .top(px(-1.5))
                .left(px(-1.5))
                .size(px(8.))
                .rounded_full()
                .bg(colour(theme.dot_cutout())),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_full()
                .bg(colour(theme.t_2)),
        )
        .into_any_element()
}

/// What the bar group's tests draw in, as the kit's own (`althar_kit::primitives::harness`, which is the kit's
/// alone): a window of GPUI's test app with the kit's fonts and theme, showing what a test makes 16px in from its
/// top-left corner, and what a frame of it drew as the gallery reads it.
#[cfg(test)]
#[allow(dead_code, reason = "each test uses what it needs")]
pub(crate) mod harness {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use althar_kit::{ActiveTheme, Appearance, Theme, observe::Node, text::Typed};
    use gpui_kit::{
        AnyElement, App, Context, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
        ParentElement, Pixels, Point, Render, Styled, TestAppContext, TestDispatcher,
        VisualTestContext, Window, div, point, px,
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

    /// A test app with the kit's fonts and theme in place.
    pub(crate) fn app() -> TestAppContext {
        let app = TestAppContext::build(TestDispatcher::new(0), None);
        app.update(|cx| {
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
        let (_, cx) = app.add_window_view(|_, _| Harness {
            draw: Box::new(draw),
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

    /// A press at `at`, down and up, and the frame after it.
    pub(crate) fn click(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_click(at, Modifiers::none());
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
    }

    /// Words typed into what has focus, a character at a time, each with the frame after it.
    pub(crate) fn typed(words: &str, cx: &mut VisualTestContext) {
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
    pub(crate) fn inside(dx: f32, dy: f32) -> Point<Pixels> {
        point(px(16. + dx), px(16. + dy))
    }

    /// The nodes the last frame drew with a role, as the gallery reads them.
    pub(crate) fn nodes(cx: &mut VisualTestContext) -> Vec<Node> {
        cx.update(|window, _| althar_kit::observe::nodes(window))
    }

    /// The node named `name` with the role `role`, as last drawn.
    pub(crate) fn node(cx: &mut VisualTestContext, role: gpui_kit::Role, name: &str) -> Node {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("no {role:?} named {name:?}"))
    }

    /// The middle of a node, where a press lands on it.
    pub(crate) fn middle(node: &Node) -> Point<Pixels> {
        node.bounds.center()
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

    /// The pointer moved to `at`, and the frame after it.
    pub(crate) fn hover(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(at, None, Modifiers::none());
        frame(cx);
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
}

#[cfg(test)]
mod tests {
    use althar_kit::foundations::IconName;
    use gpui_kit::{IntoElement, Role};

    use super::{ChromeButton, harness::*};

    /// `Pressing`'s play: a press calls it once.
    #[test]
    fn a_press_calls_it_once() {
        let presses = Count::default();
        let mut app = app();
        let pressed = presses.clone();
        let cx = open(&mut app, move |_, _| {
            let pressed = pressed.clone();
            ChromeButton::new("knowledge", IconName::Knowledge, "Knowledge")
                .compact(true)
                .on_click(move |_, _, _| pressed.bump())
                .into_any_element()
        });
        let button = node(cx, Role::Button, "Knowledge");
        click(middle(&button), cx);
        assert_eq!(presses.get(), 1);
    }

    /// `WithKey`'s play: its key isn't on the bar, and shows in its tooltip once it is pointed at.
    #[test]
    fn its_key_shows_only_in_its_tooltip() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ChromeButton::new("graph", IconName::Branch, "Graph")
                .kbd("g")
                .into_any_element()
        });
        assert_eq!(texts(cx), ["Graph"]);
        let button = node(cx, Role::Button, "Graph");
        hover(middle(&button), cx);
        after(std::time::Duration::from_millis(400), cx);
        let texts = texts(cx);
        assert!(texts.iter().any(|text| text == "g"), "{texts:?}");
        let tip = nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::Tooltip)
            .expect("a tooltip");
        assert_eq!(tip.node.label(), Some("Graph g"));
        assert_eq!(
            node(cx, Role::Button, "Graph").node.description(),
            Some("Graph g")
        );
    }

    /// `Marked`'s play: what the dot says is its description.
    #[test]
    fn its_mark_describes_it() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ChromeButton::new("more", IconName::More, "More for this task")
                .compact(true)
                .mark("Resolve conflicts automatically: on")
                .into_any_element()
        });
        let button = node(cx, Role::Button, "More for this task");
        assert_eq!(
            button.node.description(),
            Some("Resolve conflicts automatically: on")
        );
    }

    /// Compact, its label is its name and isn't drawn; open, it says so.
    #[test]
    fn compact_it_is_named_and_open_it_says_so() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ChromeButton::new("knowledge", IconName::Knowledge, "Knowledge")
                .compact(true)
                .expanded(true)
                .into_any_element()
        });
        assert!(texts(cx).is_empty());
        let button = node(cx, Role::Button, "Knowledge");
        assert_eq!(button.node.is_expanded(), Some(true));
        assert_eq!(f32::from(button.bounds.size.width), 26.);
    }

    /// The count is for the eye: drawn after the label, not said.
    #[test]
    fn its_count_is_drawn_not_said() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ChromeButton::new("waits", IconName::Knowledge, "Waiting")
                .count(3)
                .into_any_element()
        });
        assert_eq!(texts(cx), ["Waiting", "3"]);
        node(cx, Role::Button, "Waiting");
    }
}
