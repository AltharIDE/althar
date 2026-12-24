//! What a builder reads a component's props with, and the nodes it is given to draw (React's `ReactNode`: a string, a
//! number, an element, an array of them, a `Fragment`, or nothing).

use std::rc::Rc;

use althar_kit::{
    Appearance,
    primitives::{Opener, Opening},
    slot::{Slottable, Slotted},
};
use althar_tokens as tokens;
use gpui_kit::{AnyElement, ElementId, IntoElement, ParentElement, SharedString, Styled, div};
use serde::de::DeserializeOwned;

use super::{
    Frame, Handler, Scope,
    draw::{Drawn, DrawnSlotted},
    html,
    scope::{Content, Slot},
};
use crate::data::{Element, ElementKind, FnRef, Value};

/// A component's props as a story gives them, where it is drawn.
#[derive(Clone)]
pub struct Props<'a> {
    value: &'a Value,
    at: Scope,
    renders: Option<&'a Value>,
}

/// The props of the first `module` in what was rendered.
fn find<'v>(value: &'v Value, module: &str) -> Option<&'v Value> {
    match value {
        Value::Element(element) => match &element.kind {
            ElementKind::Component(of) if &**of == module => Some(&element.props),
            // Among what it holds first, then in whatever else it is given (`end={<TaskHeader … />}`).
            _ => (element.props.get("children"))
                .and_then(|children| find(children, module))
                .or_else(|| {
                    (element.props.entries().unwrap_or_default().iter())
                        .filter(|(key, _)| &**key != "children")
                        .find_map(|(_, value)| find(value, module))
                }),
        },
        Value::Array(items) => items.iter().find_map(|item| find(item, module)),
        _ => None,
    }
}

impl<'a> Props<'a> {
    pub fn new(value: &'a Value, at: Scope) -> Props<'a> {
        Props {
            value,
            at,
            renders: None,
        }
    }

    /// A story's own component's: with what React rendered of it.
    pub fn rendering(mut self, renders: Option<&'a Value>) -> Props<'a> {
        self.renders = renders;
        self
    }

    /// What a story's own component rendered at first, for a builder that draws it again as its state changes.
    #[cfg(all(
        feature = "board",
        feature = "composer",
        feature = "outputs",
        feature = "thread"
    ))]
    pub fn renders(&self) -> Option<&'a Value> {
        self.renders
    }

    /// The props a story's own component first gave the `module` it renders: what its builder keeps of it.
    #[cfg(any(feature = "screens", all(feature = "thread", feature = "composer")))]
    pub fn rendered(&self, module: &str) -> Option<&'a Value> {
        self.renders.and_then(|renders| find(renders, module))
    }

    /// [`Props::rendered`]'s, to read as any component's.
    #[cfg(any(feature = "screens", all(feature = "thread", feature = "composer")))]
    pub fn rendered_props(&self, module: &str) -> Option<Props<'a>> {
        (self.rendered(module)).map(|props| Props::new(props, self.at.clone()))
    }

    /// Whether a story's own component gives the first `module` it renders none of `key`: a prop its story takes away
    /// (`picker={undefined}`), which the export leaves out of its props as one it never named; or, where the story is
    /// that component, given its args, whether they set it to `undefined`.
    pub fn takes_away(&self, module: &str, key: &str) -> bool {
        if self.renders.is_none() {
            return (self.at.drawing().taken.iter()).any(|taken| &**taken == key);
        }
        (self.renders.and_then(|renders| find(renders, module)))
            .is_some_and(|props| props.get(key).is_none())
    }

    /// The props, whole.
    pub fn value(&self) -> &'a Value {
        self.value
    }

    /// One prop as it is given, if it is.
    pub fn raw(&self, key: &str) -> Option<&'a Value> {
        self.value.get(key)
    }

    /// The props, whole, read into a component's struct of data (`#[serde(rename_all = "camelCase")]`). Its nodes and
    /// handlers aren't data: an `Option` field given one reads as `None`, and it is read with [`Props::node`] or
    /// [`Props::handler`]. Fails loudly, naming the story, where they don't read as `T`.
    pub fn de<T: DeserializeOwned>(&self) -> T {
        self.try_de().unwrap_or_else(|error| {
            panic!(
                "{}: {}'s props don't read as {}: {error}",
                self.at.drawing().id,
                self.at.path(),
                std::any::type_name::<T>()
            )
        })
    }

    pub fn try_de<T: DeserializeOwned>(&self) -> Result<T, serde::de::value::Error> {
        T::deserialize(self.value)
    }

    /// One prop read as `T`; `None` where it isn't given or is null. Fails loudly where it doesn't read as `T`.
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let value = self.raw(key).filter(|value| !value.is_null())?;
        Some(T::deserialize(value).unwrap_or_else(|error| {
            panic!(
                "{}: {}'s {key} doesn't read as {}: {error}",
                self.at.drawing().id,
                self.at.path(),
                std::any::type_name::<T>()
            )
        }))
    }

    pub fn str(&self, key: &str) -> Option<&'a str> {
        self.raw(key).and_then(Value::str)
    }

    /// A prop's words: a string, a number, or an array or fragment of them (`{count} files`), joined; "" if none.
    pub fn text(&self, key: &str) -> SharedString {
        let mut words = String::new();
        if let Some(value) = self.raw(key) {
            text_of(value, &mut words);
        }
        words.into()
    }

    /// A boolean prop: false where it isn't given.
    pub fn bool(&self, key: &str) -> bool {
        self.raw(key).and_then(Value::bool).unwrap_or(false)
    }

    pub fn f32(&self, key: &str) -> Option<f32> {
        self.raw(key)
            .and_then(Value::f64)
            .map(|number| number as f32)
    }

    /// A `ReactNode` prop, drawn: `None` where it draws nothing. Several nodes (an array, a fragment) are drawn in a
    /// flex row; a component that lays them out one by one reads them with [`Props::nodes`].
    pub fn node(&self, key: &str) -> Option<AnyElement> {
        let mut nodes = self.nodes(key);
        match nodes.len() {
            0 => None,
            1 => nodes.pop().map(IntoElement::into_any_element),
            // In a line where each is inline-level, else one under another, as a block has them.
            _ => {
                let inline =
                    (nodes.iter()).all(|node| node.element().is_none_or(super::html::is_inline));
                let part = if inline { div().flex() } else { div() };
                Some(part.children(nodes).into_any_element())
            }
        }
    }

    /// A `ReactNode` prop as the nodes React renders of it, a fragment's and an array's one by one.
    pub fn nodes(&self, key: &str) -> Vec<Node> {
        match self.raw(key) {
            Some(value) => Node::flatten(value, &self.at.child(key)),
            None => Vec::new(),
        }
    }

    /// A `ReactNode` prop a part puts things on, as Radix's `asChild` child ([`SlotNode`]): its first node.
    #[allow(
        dead_code,
        reason = "a story's builder reads it; the stories ported so far don't yet"
    )]
    pub fn slottable(&self, key: &str) -> Option<SlotNode> {
        self.nodes(key).into_iter().next().map(SlotNode)
    }

    /// `children`, drawn, one element for each node.
    pub fn children(&self) -> Vec<AnyElement> {
        self.nodes("children")
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect()
    }

    /// A function prop (`$fn`), as a handler that records its calls in the story's call log.
    pub fn handler(&self, key: &str) -> Option<Handler> {
        let function = self.function(key)?;
        Some(Handler::new(
            Rc::new(function.clone()),
            self.at.drawing().calls.clone(),
        ))
    }

    /// A mock the story's file holds (`const onInstall = fn()`) and its own component calls, for the builder that
    /// stands for that component.
    #[cfg(any(feature = "chrome", feature = "setup", feature = "screens"))]
    pub fn mock(&self, name: &str) -> Handler {
        let function = FnRef {
            name: name.into(),
            mock: true,
            module: None,
        };
        Handler::new(Rc::new(function), self.at.drawing().calls.clone())
    }

    /// How many times the story's function `name` has been called: what a story's own state follows, where its
    /// builder holds that state (`Heard`'s Arrive, which sets what Behind heard).
    #[cfg(feature = "composer")]
    pub fn called(&self, name: &str) -> usize {
        self.at.drawing().calls.of(name).len()
    }

    /// A function prop as the export names it: its name, and the module that exports it where the kit does.
    pub fn function(&self, key: &str) -> Option<&'a FnRef> {
        match self.raw(key)? {
            Value::Fn(function) => Some(function),
            _ => None,
        }
    }

    /// An object prop, as props of its own.
    pub fn at(&self, key: &str) -> Option<Props<'a>> {
        let value = self.raw(key)?;
        value.entries()?;
        Some(Props::new(value, self.at.child(key)))
    }

    /// An array prop's items, each as props of its own: `props.list("cells")` for `States`' cells.
    pub fn list(&self, key: &str) -> Vec<Props<'a>> {
        self.raw(key)
            .and_then(Value::array)
            .map(|items| {
                items
                    .iter()
                    .enumerate()
                    .map(|(at, item)| Props::new(item, self.at.child(format_args!("{key}{at}"))))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// An id for the component, the same from frame to frame: its place in the story's tree.
    pub fn id(&self) -> ElementId {
        self.at.id()
    }

    /// A prop a story's own component keeps in `useState` and sets through the handler `setter`, where its first
    /// render passes that state's setter (which the export writes as `nothing`): kept from frame to frame from what
    /// the first render gave, and set by what the component gives the setter, as React's state is. `None` where the
    /// handler isn't such a setter, so the prop is the story's as it is.
    pub fn held_as<T: DeserializeOwned + 'static>(
        &self,
        key: &str,
        setter: &str,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::App,
    ) -> Option<gpui_kit::Entity<Option<T>>> {
        if &*self.function(setter)?.name != "nothing" {
            return None;
        }
        let first: Option<T> = self.get(key);
        Some(window.use_keyed_state(
            (self.id(), SharedString::from(format!("held {key}"))),
            cx,
            |_, _| first,
        ))
    }

    /// [`Props::held_as`] for a string.
    pub fn held(
        &self,
        key: &str,
        setter: &str,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::App,
    ) -> Option<gpui_kit::Entity<Option<SharedString>>> {
        self.held_as(key, setter, window, cx)
    }

    /// What the story is drawn into.
    pub fn frame(&self) -> Frame {
        self.at.drawing().frame
    }

    pub fn appearance(&self) -> Appearance {
        self.at.drawing().appearance
    }

    /// The theme's tokens.
    pub fn theme(&self) -> &'static tokens::Theme {
        self.appearance().tokens()
    }

    /// A custom property an element above set (`--lane-min`), as written.
    pub fn var(&self, name: &str) -> Option<Rc<str>> {
        self.at.var(name)
    }

    /// A CSS length in px, read as the story's CSS is: `var()` through what's set above and the theme, `vw` of
    /// the viewport (`props.css_px(&props.var("--measure")?)`).
    pub fn css_px(&self, value: &str) -> Option<f32> {
        let drawing = self.at.drawing();
        let var = |name: &str| self.at.var(name);
        super::css::px_of(
            value,
            &super::Reading {
                theme: drawing.appearance.tokens(),
                var: &var,
                viewport: (
                    f32::from(drawing.frame.viewport.width),
                    f32::from(drawing.frame.viewport.height),
                ),
            },
        )
    }

    /// A component given its `style`, as a React component spreads it on its root: the box of it (its width, its
    /// limits, how it grows), over the component's own (`<NeedList style={{ maxWidth: 760 }}>`).
    #[cfg(any(
        feature = "board",
        feature = "browser",
        feature = "files",
        feature = "home",
        feature = "outputs",
        feature = "setup",
        feature = "thread"
    ))]
    pub fn placed<S: Styled>(&self, component: S) -> S {
        use super::css::ReadStyle as _;
        let Some(style) = self.raw("style") else {
            return component;
        };
        let drawing = self.at.drawing();
        let var = |name: &str| self.at.var(name);
        let mut css = althar_kit::css::Css::default();
        css.read_style(
            style,
            &super::Reading {
                theme: drawing.appearance.tokens(),
                var: &var,
                viewport: (
                    f32::from(drawing.frame.viewport.width),
                    f32::from(drawing.frame.viewport.height),
                ),
            },
        );
        let item = althar_kit::css::Css {
            grow: css.grow,
            shrink: css.shrink,
            basis: css.basis,
            align_self: css.align_self,
            width: css.width,
            min_width: css.min_width,
            max_width: css.max_width,
            height: css.height,
            min_height: css.min_height,
            max_height: css.max_height,
            ..althar_kit::css::Css::default()
        };
        item.apply_box(component, 13.)
    }

    /// An attribute an element above set for what it holds (`data-term`).
    #[allow(
        dead_code,
        reason = "a story's builder reads it; the stories ported so far don't yet"
    )]
    pub fn attr(&self, name: &str) -> Option<Rc<str>> {
        self.at.attr(name)
    }

    /// Where it is drawn.
    pub fn scope(&self) -> &Scope {
        &self.at
    }

    /// The story's id.
    #[allow(
        dead_code,
        reason = "a story's builder reads it; the stories ported so far don't yet"
    )]
    pub fn story(&self) -> &str {
        &self.at.drawing().id
    }
}

/// The words of a node: its strings and numbers, joined.
fn text_of(value: &Value, words: &mut String) {
    match value {
        Value::String(text) => words.push_str(text),
        Value::Number(number) => words.push_str(&number_text(*number)),
        Value::Array(items) => items.iter().for_each(|item| text_of(item, words)),
        Value::Element(element) if element.is_fragment() || element.is_html() => {
            if let Some(children) = element.props.get("children") {
                text_of(children, words);
            }
        }
        _ => {}
    }
}

/// A number as JavaScript prints it.
pub fn number_text(number: f64) -> String {
    if number.fract() == 0. && number.abs() < 1e21 {
        format!("{}", number as i64)
    } else {
        format!("{number}")
    }
}

/// One node of a story's tree, where it is drawn: an element, or a string or number to draw as text. Drawn as it is
/// laid out (`IntoElement`).
#[derive(Clone)]
pub struct Node {
    pub(super) what: What,
    pub(super) at: Scope,
}

#[derive(Clone)]
pub(super) enum What {
    Value(Value),
    /// A story drawn by hand (`Registry::story`), given its args.
    Story,
}

impl Node {
    /// What React renders of `value` at `at`: a fragment's and an array's nodes one by one, nothing for null or a
    /// boolean, and where a decorator puts the story, the story.
    pub fn flatten(value: &Value, at: &Scope) -> Vec<Node> {
        let mut found = Vec::new();
        flatten(value, at, &mut found);
        found
            .into_iter()
            .enumerate()
            .map(|(index, (what, scope))| Node {
                what,
                at: scope.child(index),
            })
            .collect()
    }

    /// The nodes the story draws at `at`, under the decorators outside it.
    pub fn story(at: &Scope) -> Vec<Node> {
        let mut found = Vec::new();
        story(at, &mut found);
        found
            .into_iter()
            .enumerate()
            .map(|(index, (what, scope))| Node {
                what,
                at: scope.child(index),
            })
            .collect()
    }

    pub fn value(&self) -> Option<&Value> {
        match &self.what {
            What::Value(value) => Some(value),
            What::Story => None,
        }
    }

    /// The element it is, if it is one.
    pub fn element(&self) -> Option<&Element> {
        self.value()?.element()
    }

    /// Whether it is the kit component `export` of `module`.
    pub fn is(&self, module: &str, export: &str) -> bool {
        self.element()
            .is_some_and(|element| element.module() == Some(module) && &*element.name == export)
    }

    /// Its words, if it is a string or a number.
    pub fn text(&self) -> Option<SharedString> {
        match self.value()? {
            Value::String(text) => Some(SharedString::from(text.to_string())),
            Value::Number(number) => Some(number_text(*number).into()),
            _ => None,
        }
    }

    /// Its props, if it is an element.
    pub fn props(&self) -> Option<Props<'_>> {
        Some(Props::new(&self.element()?.props, self.at.clone()))
    }

    pub fn scope(&self) -> &Scope {
        &self.at
    }
}

impl IntoElement for Node {
    type Element = AnyElement;

    fn into_element(self) -> AnyElement {
        Drawn(self).into_any_element()
    }
}

/// A node a part puts things on (`althar_kit::slot`): an HTML element takes the part's ARIA, focus handle and handlers
/// on itself, as Radix's `Slot` merges them onto a story's `<button>` or `<span>`; anything else is drawn as it is.
pub struct SlotNode(pub Node);

impl Slottable for SlotNode {
    fn slotted(self, slotted: Slotted) -> (AnyElement, bool) {
        match self.0.element() {
            Some(element) if element.is_html() => {
                let focusable = html::focusable(element);
                // A control of the page's own is where Tab goes, with the focus the part gives it.
                let slotted = Slotted {
                    focus: slotted.focus.map(|focus| focus.tab_stop(focusable)),
                    ..slotted
                };
                (DrawnSlotted(self.0, slotted).into_any_element(), focusable)
            }
            _ => (self.0.into_any_element(), false),
        }
    }
}

/// What opens an overlay, when a story's own element does: it says what the overlay tells it.
impl althar_kit::primitives::Presses for SlotNode {}

impl Opener for SlotNode {
    fn opening(self, opening: Opening) -> (AnyElement, bool) {
        self.slotted(Slotted::from(&opening))
    }
}

fn flatten(value: &Value, at: &Scope, found: &mut Vec<(What, Scope)>) {
    match value {
        Value::String(text) if text.is_empty() => {}
        Value::String(_) | Value::Number(_) | Value::Thrown(_) => {
            found.push((What::Value(value.clone()), at.clone()))
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                flatten(item, &at.child(index), found);
            }
        }
        Value::Element(element) if element.is_fragment() || contents_only(element) => {
            if let Some(children) = element.props.get("children") {
                flatten(children, &at.child(&*element.name), found);
            }
        }
        Value::Element(_) => found.push((What::Value(value.clone()), at.clone())),
        Value::Story(_) => story(at, found),
        _ => {}
    }
}

/// An HTML element that is only `display: contents`: its children are its parent's.
fn contents_only(element: &Element) -> bool {
    element.is_html()
        && element.props.get("className").is_none()
        && element
            .props
            .get("style")
            .and_then(Value::entries)
            .is_some_and(|style| {
                style.len() == 1
                    && style[0].0.as_ref() == "display"
                    && style[0].1.str() == Some("contents")
            })
}

/// What `$story` draws at `at`: the decorator inside the one it is in, or the story itself.
fn story(at: &Scope, found: &mut Vec<(What, Scope)>) {
    let drawing = at.drawing().clone();
    match at.slot() {
        Slot::Content => match &drawing.content {
            Content::Tree(tree) => flatten(tree, &at.child("story"), found),
            Content::Drawn(_) => found.push((What::Story, at.child("story"))),
        },
        Slot::Decorator(index) => {
            let below = match index {
                0 => Slot::Content,
                index => Slot::Decorator(index - 1),
            };
            let inner = at.with_slot(below).child(format_args!("decorator{index}"));
            if let Some(decorator) = drawing.decorators.get(index) {
                flatten(decorator, &inner, found);
            }
        }
    }
}
