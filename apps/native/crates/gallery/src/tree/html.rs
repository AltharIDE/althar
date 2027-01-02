//! HTML elements, drawn as Chromium draws them in the kit's preview: the browser's own sheet for the tag (as its
//! `html.css` gives it, with base.css's reset of controls under `.ch-root`), the classes registered for it, then its
//! inline style; its role and name as Chromium's accessibility tree has them.
//!
//! GPUI lays out boxes as blocks, flex and grid. A block's run of text and inline elements is one text of several
//! looks where it can be (a paragraph's bold word), which GPUI cuts with "…" where CSS does, and otherwise the kit's
//! inline formatting context (`althar_kit::text::inline`): words, inline elements with their own boxes and atomic
//! boxes, in lines as Chromium breaks and stacks them. A grid whose tracks GPUI's grid can't say (`1fr 640px`) is a
//! column of rows, each a row of cells sized as its tracks.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _},
    control::{FOCUS_OFFSET, FOCUS_WIDTH, outline, round_what_holds_it},
    css::{ListType, Marker},
    forced::{self, Kind},
    observe::{DomSaid, Observe as _},
    primitives::{Code, OpenWith},
    slot::Slotted,
    text::inline::{Atom, Inline, Span},
    theme::colour,
};
use gpui_kit::{
    AnyElement, DefiniteLength, Div, FlexDirection, InteractiveElement as _, IntoElement,
    ParentElement, Position, Refineable as _, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled, StyledText, TextRun, TextStyle, Window, div,
    line_height_normal, point, px, relative, scaled,
};

use super::{
    Props, Scope,
    css::{Align, Css, Display, Len, ReadStyle as _, Reading, Track},
    props::Node,
    registry::{Class, registry},
};
use crate::{
    data::{Element, ElementKind, Value},
    stories::primitives::hover_card::opened_by,
};

/// The tags the gallery draws; anything else is a story it can't draw yet.
pub const TAGS: &[&str] = &[
    "Fragment",
    "div",
    "span",
    "p",
    "ul",
    "ol",
    "li",
    "code",
    "kbd",
    "pre",
    "b",
    "strong",
    "em",
    "i",
    "small",
    "a",
    "button",
    "section",
    "article",
    "header",
    "footer",
    "nav",
    "main",
    "aside",
    "figure",
    "figcaption",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "output",
    "label",
    "br",
    "hr",
    "svg",
    "g",
    "rect",
    "text",
    "iframe",
    "input",
    "textarea",
    "form",
    "fieldset",
    "mark",
    "s",
    "u",
    "abbr",
    "time",
];

/// The browser's own sheet for a tag (Chromium's `html.css`), with base.css's reset of controls in `.ch-root`.
fn sheet(tag: &str, props: &Value, dark: bool) -> &'static str {
    match tag {
        "div" | "section" | "article" | "header" | "footer" | "nav" | "main" | "aside"
        | "figcaption" | "form" => "display: block",
        "p" => "display: block; margin: 1em 0",
        "ul" | "ol" => "display: block; margin: 1em 0; padding-left: 40px",
        "li" => "display: list-item",
        "figure" => "display: block; margin: 1em 40px",
        "fieldset" => {
            "display: block; margin: 0 2px; padding: 0.35em 0.75em 0.625em; border: 2px solid #767676"
        }
        "h1" => "display: block; font-size: 2em; margin: 0.67em 0; font-weight: 700",
        "h2" => "display: block; font-size: 1.5em; margin: 0.83em 0; font-weight: 700",
        "h3" => "display: block; font-size: 1.17em; margin: 1em 0; font-weight: 700",
        "h4" => "display: block; margin: 1.33em 0; font-weight: 700",
        "h5" => "display: block; font-size: 0.83em; margin: 1.67em 0; font-weight: 700",
        "h6" => "display: block; font-size: 0.67em; margin: 2.33em 0; font-weight: 700",
        "b" | "strong" => "font-weight: 700",
        "em" | "i" => "font-style: italic",
        "small" => "font-size: 0.83em",
        "code" | "kbd" => "font-family: monospace",
        "pre" => "display: block; font-family: monospace; white-space: pre; margin: 1em 0",
        "mark" => "background: #ffff00; color: #000000",
        "u" => "text-decoration: underline",
        // `-webkit-link`, which is lighter where the page's `color-scheme` is dark, as the kit's dark theme sets it.
        "a" if props.get("href").is_some() && dark => "color: #9e9eff; text-decoration: underline",
        "a" if props.get("href").is_some() => "color: #0000ee; text-decoration: underline",
        // base.css: `font: inherit; color: inherit; background: none; border: none; margin: 0; padding: 0`.
        "button" => "display: inline-block",
        // Twenty letters of the preview's font wide and a line of it high.
        "input" => "display: inline-block; width: 188px",
        "textarea" => "display: inline-block; width: 181px; height: 32px",
        "iframe" => "display: inline-block; width: 300px; height: 150px; border: 2px solid #767676",
        "svg" => "display: inline-block",
        "hr" => "display: block; margin: 0.5em 0; border: 1px solid #c0c0c0",
        _ => "",
    }
}

/// The element's CSS: the browser's, its classes', its style's; and the classes registered as functions, to put on
/// its div; and the classes it names that nothing registered.
pub struct Read {
    pub css: Css,
    pub styles: Vec<fn(Div, &Props) -> Div>,
    pub unregistered: Vec<Rc<str>>,
}

/// Reads an element's CSS at `at`.
pub fn read(element: &Element, at: &Scope) -> Read {
    let props = &element.props;
    let drawing = at.drawing();
    let style = props.get("style");
    // Its own custom properties are read by its own declarations too.
    let own: Vec<(Rc<str>, Rc<str>)> = style
        .and_then(Value::entries)
        .map(|entries| {
            entries
                .iter()
                .filter(|(key, _)| key.starts_with("--"))
                .filter_map(|(key, value)| match value {
                    Value::String(text) => Some((key.clone(), text.clone())),
                    Value::Number(number) => Some((key.clone(), number.to_string().into())),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let var = |name: &str| {
        own.iter()
            .rev()
            .find(|(own, _)| &**own == name)
            .map(|(_, value)| value.clone())
            .or_else(|| at.var(name))
    };
    let reading = Reading {
        theme: drawing.appearance.tokens(),
        var: &var,
        viewport: (
            f32::from(drawing.frame.viewport.width),
            f32::from(drawing.frame.viewport.height),
        ),
    };
    let mut read = Read {
        css: Css::default(),
        styles: Vec::new(),
        unregistered: Vec::new(),
    };
    let dark = drawing.appearance == althar_kit::Appearance::Dark;
    read.css
        .read_text(sheet(&element.name, props, dark), &reading);
    for class in classes(props) {
        match registry().class_of(class) {
            Some(Class::Css(css)) => read.css.read_text(css, &reading),
            Some(Class::Style(style)) => read.styles.push(style),
            None => read.unregistered.push(class.into()),
        }
    }
    if let Some(style) = style {
        read.css.read_style(style, &reading);
    }
    if let Some(said) = at.attr(WITHIN) {
        read.css.read_text(&said, &reading);
    }
    read
}

/// What the class of the element this one stands directly in says of it ([`super::registry::Registry::within`]).
pub const WITHIN: &str = "gallery-within";

/// The classes an element's `className` names (`src/…/Icon.stories.module.css#cell`).
pub fn classes(props: &Value) -> impl Iterator<Item = &str> {
    props
        .get("className")
        .and_then(Value::str)
        .unwrap_or_default()
        .split_whitespace()
}

/// Draws an HTML element at `at`, with what a part puts on it where it is the part's `asChild` child.
pub fn draw(
    element: &Element,
    at: &Scope,
    slotted: Option<Slotted>,
    window: &mut Window,
) -> AnyElement {
    let tag = &*element.name;
    althar_kit::css::value::drawn_at(window.scale_factor());
    let Read { css, styles, .. } = read(element, at);
    let parent_font = f32::from(window.text_style().font_size.to_pixels(window.rem_size()));
    let em = css.font_px(parent_font);
    let display = css.display.unwrap_or(Display::Inline);
    if display == Display::None || element.props.get("hidden").and_then(Value::bool) == Some(true) {
        return div().hidden().into_any_element();
    }

    // What it passes down that GPUI's text style doesn't, and what its classes say of what is directly in it.
    let mut inner = at.clone();
    let within = classes(&element.props).find_map(|class| registry().within_of(class));
    if within.is_some() || at.attr(WITHIN).is_some() {
        inner = inner.with_attr(WITHIN.into(), within.unwrap_or_default().into());
    }
    for (name, value) in &css.vars {
        inner = inner.with_var(name.clone(), value.clone());
    }
    if let Some(case) = css.case {
        inner = inner.with_case(case);
    }
    if let Some(entries) = element.props.entries() {
        for (key, value) in entries.iter() {
            if key.starts_with("data-")
                && let Some(text) = value.str()
            {
                inner = inner.with_attr(key.clone(), text.into());
            }
        }
    }
    if let Some(listed) = css.list_style {
        inner = inner.with_attr(
            "list-style".into(),
            if listed { "disc" } else { "none" }.into(),
        );
    }

    let mut part = css.apply_box(div(), em);
    let props = Props::new(&element.props, at.clone());
    for style in &styles {
        part = style(part, &props);
    }
    let nodes = match tag {
        "svg" | "iframe" | "input" | "textarea" | "br" | "hr" => Vec::new(),
        _ => Props::new(&element.props, inner.with_placed(true)).nodes("children"),
    };

    part = match tag {
        "svg" => svg(part, element, &inner),
        "br" => return div().w_full().into_any_element(),
        // Empty, it is a line high and stands on that line's baseline.
        "input" => part.child("\u{a0}"),
        _ => match display {
            Display::Flex | Display::InlineFlex => flex(part, &css, nodes, em),
            Display::Grid | Display::InlineGrid => grid(part, &css, nodes, em),
            _ => block(part, &css, nodes, &inner, em, window),
        },
    };
    if tag == "li" && inner.attr("list-style").as_deref() != Some("none") {
        let padding = |side: usize| css.padding[side].and_then(|len| len.px(em)).unwrap_or(0.);
        let marker = Marker::new(ListType::Disc, 1, (padding(3), padding(0)), None);
        part = part.relative().children(marker);
    }

    // A story's own control whose focus is forced wears base.css's ring, which is all it says of `:focus-visible`.
    if focusable(element) && forced::take(Kind::new(tag)).focus_visible {
        let radius = css.radius[0].and_then(|radius| radius.px(em)).unwrap_or(0.);
        let ink = colour(at.drawing().appearance.tokens().signal);
        let ring = outline(radius, FOCUS_OFFSET, FOCUS_WIDTH, ink);
        let ring = match radius {
            0. => ring.rounded_none(),
            _ => ring,
        };
        part = part
            .relative()
            .child(round_what_holds_it(ring, FOCUS_OFFSET + FOCUS_WIDTH));
    }

    let field = (element.props.get("aria-label").and_then(Value::str))
        .filter(|_| matches!(tag, "input" | "textarea"))
        .and_then(|name| at.drawing().fields.borrow().get(name).cloned());
    if let Some(field) = field {
        part = part.track_focus(&field);
    }

    let part = accessible(part, tag, element, &inner, slotted);
    let part = match (css.zoom, css.scale) {
        (Some(zoom), _) => zoomed(part, &css, zoom, em),
        (None, Some(scale)) => scaled(part, scale).into_any_element(),
        (None, None) => part,
    };
    // `z-index`, over what is around it.
    let part = match css.extra.z_index.flatten() {
        Some(level) if css.position == Some(Position::Absolute) => {
            althar_kit::css::el::stacked(part, level)
        }
        _ => part,
    };
    althar_kit::observe::dom_element(part, said(element))
}

/// An element of a story's own as a play finds it on the page: its tag, its classes, the attributes written on it and
/// its own words.
fn said(element: &Element) -> DomSaid {
    let mut said = DomSaid {
        tag: element.name.to_string().into(),
        classes: classes(&element.props)
            .map(|class| class.rsplit('#').next().unwrap_or(class).to_owned().into())
            .collect(),
        ..DomSaid::default()
    };
    for (name, value) in element
        .props
        .entries()
        .iter()
        .flat_map(|props| props.iter())
    {
        let written = name.starts_with("data-")
            || name.starts_with("aria-")
            || matches!(
                &**name,
                "id" | "role" | "title" | "href" | "src" | "alt" | "type" | "name"
            );
        let value = match value {
            Value::String(text) => text.to_string(),
            Value::Number(number) => super::props::number_text(*number),
            // React writes `aria-hidden` and `data-x` of a boolean as its word.
            Value::Bool(on) if name.contains('-') => on.to_string(),
            _ => continue,
        };
        if written {
            said.attrs.push((name.to_string().into(), value.into()));
        }
    }
    let mut own = String::new();
    let mut read = |value: &Value| match value {
        Value::String(text) => own.push_str(text),
        Value::Number(number) => own.push_str(&super::props::number_text(*number)),
        _ => {}
    };
    match element.props.get("children") {
        Some(Value::Array(items)) => items.iter().for_each(&mut read),
        Some(one) => read(one),
        None => {}
    }
    said.text = own.into();
    said
}

/// `zoom`: the element laid out at its own size and drawn, and laid out among its siblings, at the zoomed one. Where
/// its size is its own (width and height in px), a box of the zoomed size holds it; otherwise only how it is drawn is
/// zoomed.
fn zoomed(part: AnyElement, css: &Css, zoom: f32, em: f32) -> AnyElement {
    let (Some(width), Some(height)) = (
        css.width.and_then(|width| width.px(em)),
        css.height.and_then(|height| height.px(em)),
    ) else {
        return scaled(part, zoom)
            .origin(point(0., 0.))
            .zoom()
            .into_any_element();
    };
    let mut room = div().relative().w(px(width * zoom)).h(px(height * zoom));
    let style = room.style();
    style.flex_grow = css.grow;
    style.flex_shrink = css.shrink.or(Some(1.));
    room.child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .child(scaled(part, zoom).origin(point(0., 0.)).zoom()),
    )
    .into_any_element()
}

/// Whether focus can go to an element of a story: a control (`button`, a link, a field) or anything with a `tabIndex`.
pub fn focusable(element: &Element) -> bool {
    let props = &element.props;
    props.get("tabIndex").is_some()
        || match &*element.name {
            "button" | "input" | "textarea" | "select" => {
                props.get("disabled").and_then(Value::bool) != Some(true)
            }
            "a" => props.get("href").is_some(),
            _ => false,
        }
}

/// Its role and name, as Chromium's accessibility tree gives them, its `onClick`, and what a part puts on it; recorded
/// for the gallery.
fn accessible(
    part: Div,
    tag: &str,
    element: &Element,
    at: &Scope,
    slotted: Option<Slotted>,
) -> AnyElement {
    let props = &element.props;
    let on_click = Props::new(props, at.clone()).handler("onClick");
    // What it is or does beyond its role: it can't be left without an id of its own.
    let interactive = slotted.is_some() || on_click.is_some();
    let finish = |part: Stateful<Div>| {
        let part = match on_click {
            Some(on_click) => part.on_click(on_click.listener()),
            None => part,
        };
        match slotted {
            Some(slotted) => slotted.apply(part).observe().into_any_element(),
            None => part.observe().into_any_element(),
        }
    };
    if props
        .get("aria-hidden")
        .and_then(|hidden| hidden.str().map(|text| text == "true").or(hidden.bool()))
        == Some(true)
    {
        return match interactive {
            true => finish(part.id(at.id())),
            false => part.into_any_element(),
        };
    }
    let label = props.get("aria-label").and_then(Value::str);
    let words = || {
        let mut words = String::new();
        if let Some(children) = props.get("children") {
            shown_words_of(children, at, &mut words);
        }
        collapse(&words).trim().to_owned()
    };
    let explicit = props.get("role").and_then(Value::str).and_then(role_of);
    let (role, name, level) = match (explicit, tag) {
        (Some(role), _) => (role, label.map(str::to_owned), None),
        (None, "ul" | "ol") => (Role::List, label.map(str::to_owned), None),
        (None, "li") => (Role::ListItem, label.map(str::to_owned), None),
        (None, "button") => (
            Role::Button,
            Some(label.map_or_else(words, str::to_owned)),
            None,
        ),
        (None, "a") if props.get("href").is_some() => (
            Role::Link,
            Some(label.map_or_else(words, str::to_owned)),
            None,
        ),
        (None, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") => (
            Role::Heading,
            Some(label.map_or_else(words, str::to_owned)),
            tag[1..].parse::<usize>().ok(),
        ),
        (None, "section") if label.is_some() => (Role::Region, label.map(str::to_owned), None),
        (None, "nav") => (Role::Navigation, label.map(str::to_owned), None),
        (None, "article") => (Role::Article, label.map(str::to_owned), None),
        (None, "main") => (Role::Main, label.map(str::to_owned), None),
        (None, "figure") => (
            Role::Figure,
            label.map(str::to_owned).or_else(|| figcaption(props, at)),
            None,
        ),
        (None, "output") => (Role::Status, label.map(str::to_owned), None),
        (None, "input") => (Role::TextInput, label.map(str::to_owned), None),
        (None, "textarea") => (Role::MultilineTextInput, label.map(str::to_owned), None),
        (None, "svg") if label.is_some() => (Role::Image, label.map(str::to_owned), None),
        _ if interactive => return finish(part.id(at.id())),
        _ => return part.into_any_element(),
    };
    let mut part = part.id(at.id()).role(role);
    if let Some(name) = name.filter(|name| !name.is_empty()) {
        part = part.aria_label(name);
    }
    if let Some(level) = level {
        part = part.aria_level(level);
    }
    if let Some(description) = props.get("aria-description").and_then(Value::str) {
        part = part.aria_description(description.to_owned());
    }
    // An alert is read out as it appears, as a browser has it.
    if role == Role::Alert {
        return part
            .aria(Aria {
                live: Some(gpui_kit::accesskit::Live::Assertive),
                ..Aria::default()
            })
            .observe()
            .into_any_element();
    }
    finish(part)
}

/// A figure's name: its caption's words.
fn figcaption(props: &Value, at: &Scope) -> Option<String> {
    let mut words = String::new();
    let mut find = |value: &Value| {
        let mut stack = vec![value];
        while let Some(value) = stack.pop() {
            match value {
                Value::Array(items) => stack.extend(items.iter().rev()),
                Value::Element(element) if &*element.name == "figcaption" => {
                    shown_words_of(value, at, &mut words);
                    return;
                }
                _ => {}
            }
        }
    };
    find(props.get("children")?);
    let words = collapse(&words).trim().to_owned();
    (!words.is_empty()).then_some(words)
}

/// The words of a tree as a name computed from content reads them in Chromium: as they are shown, each in the
/// `text-transform` it has where it is (an `h3` in `uppercase` is named "SURFACES").
fn shown_words_of(value: &Value, at: &Scope, words: &mut String) {
    match value {
        Value::String(text) => match at.case() {
            Some(case) => words.push_str(&case.of(text)),
            None => words.push_str(text),
        },
        Value::Array(items) => items
            .iter()
            .for_each(|item| shown_words_of(item, at, words)),
        Value::Element(element) => {
            let at = match &element.kind {
                ElementKind::Html => match read(element, at).css.case {
                    Some(case) => at.with_case(case),
                    None => at.clone(),
                },
                _ => at.clone(),
            };
            match &element.kind {
                ElementKind::Local(Some(render)) => shown_words_of(render, &at, words),
                _ => {
                    if let Some(children) = element.props.get("children") {
                        shown_words_of(children, &at, words);
                    }
                }
            }
        }
        other => words_of(other, words),
    }
}

/// The words of a tree, as they are written.
fn words_of(value: &Value, words: &mut String) {
    match value {
        Value::String(text) => words.push_str(text),
        Value::Number(number) => words.push_str(&super::props::number_text(*number)),
        Value::Array(items) => items.iter().for_each(|item| words_of(item, words)),
        Value::Element(element) => {
            if let Some(children) = element.props.get("children") {
                words_of(children, words);
            }
        }
        _ => {}
    }
}

/// An ARIA role, as AccessKit's.
pub fn role_of(role: &str) -> Option<Role> {
    Some(match role {
        "alert" => Role::Alert,
        "alertdialog" => Role::AlertDialog,
        "article" => Role::Article,
        "banner" => Role::Banner,
        "button" => Role::Button,
        "checkbox" => Role::CheckBox,
        "columnheader" => Role::ColumnHeader,
        "combobox" => Role::ComboBox,
        "complementary" => Role::Complementary,
        "contentinfo" => Role::ContentInfo,
        "dialog" => Role::Dialog,
        "figure" => Role::Figure,
        "form" => Role::Form,
        "grid" => Role::Grid,
        "gridcell" => Role::GridCell,
        "group" => Role::Group,
        "heading" => Role::Heading,
        "img" | "image" => Role::Image,
        "link" => Role::Link,
        "list" => Role::List,
        "listbox" => Role::ListBox,
        "listitem" => Role::ListItem,
        "log" => Role::Log,
        "main" => Role::Main,
        "menu" => Role::Menu,
        "menubar" => Role::MenuBar,
        "menuitem" => Role::MenuItem,
        "menuitemcheckbox" => Role::MenuItemCheckBox,
        "menuitemradio" => Role::MenuItemRadio,
        "meter" => Role::Meter,
        "navigation" => Role::Navigation,
        "note" => Role::Note,
        "option" => Role::ListBoxOption,
        "progressbar" => Role::ProgressIndicator,
        "radio" => Role::RadioButton,
        "radiogroup" => Role::RadioGroup,
        "region" => Role::Region,
        "row" => Role::Row,
        "rowheader" => Role::RowHeader,
        "search" => Role::Search,
        "separator" => Role::Splitter,
        "slider" => Role::Slider,
        "status" => Role::Status,
        "switch" => Role::Switch,
        "tab" => Role::Tab,
        "table" => Role::Table,
        "tablist" => Role::TabList,
        "tabpanel" => Role::TabPanel,
        "textbox" => Role::TextInput,
        "timer" => Role::Timer,
        "toolbar" => Role::Toolbar,
        "tooltip" => Role::Tooltip,
        "tree" => Role::Tree,
        "treeitem" => Role::TreeItem,
        _ => return None,
    })
}

/// Runs of white space as one space, as `white-space: normal` draws them.
pub fn collapse(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    let mut space = false;
    for letter in text.chars() {
        if letter.is_whitespace() && letter != '\u{a0}' {
            space = true;
        } else {
            if space {
                collapsed.push(' ');
                space = false;
            }
            collapsed.push(letter);
        }
    }
    if space {
        collapsed.push(' ');
    }
    collapsed
}

fn align_of(align: Align) -> gpui_kit::AlignItems {
    match align {
        Align::Start => gpui_kit::AlignItems::FlexStart,
        Align::End => gpui_kit::AlignItems::FlexEnd,
        Align::Center => gpui_kit::AlignItems::Center,
        Align::Baseline => gpui_kit::AlignItems::Baseline,
        _ => gpui_kit::AlignItems::Stretch,
    }
}

fn justify_of(align: Align) -> gpui_kit::JustifyContent {
    match align {
        Align::End => gpui_kit::JustifyContent::FlexEnd,
        Align::Center => gpui_kit::JustifyContent::Center,
        Align::SpaceBetween => gpui_kit::JustifyContent::SpaceBetween,
        Align::SpaceAround => gpui_kit::JustifyContent::SpaceAround,
        Align::SpaceEvenly => gpui_kit::JustifyContent::SpaceEvenly,
        _ => gpui_kit::JustifyContent::FlexStart,
    }
}

fn gap(part: &mut Div, row: Option<Len>, column: Option<Len>, em: f32) {
    let style = part.style();
    if let Some(row) = row {
        style.gap.height = Some(definite(row, em));
    }
    if let Some(column) = column {
        style.gap.width = Some(definite(column, em));
    }
}

fn definite(len: Len, em: f32) -> DefiniteLength {
    match len {
        Len::Percent(share) => relative(share),
        len => px(len.px(em).unwrap_or(0.)).into(),
    }
}

/// Whether a node is a kit component over all of what holds it (`Registry::over`).
fn is_over(node: &Node) -> bool {
    let element = match &node.what {
        super::props::What::Value(value) => value.element(),
        super::props::What::Story => None,
    };
    element.is_some_and(|element| {
        (element.module()).is_some_and(|module| registry().is_over(module, &element.name))
    })
}

/// Whether a node is only white space, which a flex or grid container drops.
fn blank(node: &Node) -> bool {
    node.text().is_some_and(|text| text.trim().is_empty())
}

/// `display: flex`: GPUI's own, each node an item.
fn flex(mut part: Div, css: &Css, nodes: Vec<Node>, em: f32) -> Div {
    part = part.flex();
    let style = part.style();
    style.flex_direction = Some(css.flex_direction.unwrap_or(FlexDirection::Row));
    if css
        .flex_wrap
        .is_some_and(|wrap| wrap != gpui_kit::FlexWrap::NoWrap)
    {
        style.flex_wrap = Some(gpui_kit::FlexWrap::Wrap);
    }
    if let Some(align) = css.align_items {
        style.align_items = Some(align_of(align));
    }
    if let Some(justify) = css.justify_content {
        style.justify_content = Some(justify_of(justify));
    }
    if let Some(align) = css.align_content {
        style.align_content = Some(match align {
            Align::Start => gpui_kit::AlignContent::FlexStart,
            Align::End => gpui_kit::AlignContent::FlexEnd,
            Align::Center => gpui_kit::AlignContent::Center,
            Align::SpaceBetween => gpui_kit::AlignContent::SpaceBetween,
            _ => gpui_kit::AlignContent::Stretch,
        });
    }
    gap(&mut part, css.row_gap, css.column_gap, em);
    // Words are an anonymous item, whose spaces at its ends go as at a line's ends.
    part.children(
        nodes
            .into_iter()
            .filter(|node| !blank(node))
            .map(|node| match node.text() {
                Some(text) if text.trim() != &*text => {
                    SharedString::from(text.trim().to_owned()).into_any_element()
                }
                _ => node.into_any_element(),
            }),
    )
}

/// `display: grid`: a column of rows, each a row of cells as wide as its tracks say (one `auto` track where it says
/// none), each node in a cell placed as `justify-items` and `align-items` say.
fn grid(mut part: Div, css: &Css, nodes: Vec<Node>, em: f32) -> Div {
    let tracks = css.columns.clone().unwrap_or_else(|| {
        vec![Track::Fr {
            share: 1.,
            min_zero: false,
        }]
    });
    let nodes: Vec<Node> = nodes.into_iter().filter(|node| !blank(node)).collect();
    // Columns each as wide as what they hold (`repeat(2, max-content)`) are as wide as the widest in any row: the
    // engine's own grid, which rows laid out one by one can't be.
    if tracks.len() > 1 && tracks.iter().all(|track| *track == Track::Content) {
        return css
            .apply_container(part, em)
            .children(nodes.into_iter().map(IntoElement::into_any_element));
    }
    // What is over the grid is laid by its own insets, and takes no cell.
    let (over, nodes): (Vec<Node>, Vec<Node>) = nodes.into_iter().partition(is_over);
    let across = css.justify_items.unwrap_or(Align::Stretch);
    let down = css.align_items.unwrap_or(Align::Stretch);
    // Rows share what room the grid has beyond them, as `align-content: normal` stretches auto rows.
    let rows_grow = matches!(css.align_content, None | Some(Align::Stretch));
    part = part.flex().flex_col();
    if let Some(justify) = css.align_content {
        part.style().justify_content = Some(justify_of(justify));
    }
    gap(&mut part, css.row_gap, None, em);
    let mut nodes = nodes.into_iter().peekable();
    while nodes.peek().is_some() {
        let mut row = div().flex().flex_row().w_full();
        if rows_grow {
            row = row.flex_grow(1.);
            // In a grid as tall as it says, a row whose item lets itself be smaller than what it holds (a panel that
            // scrolls, `min-height: 0`) stays in the grid's height, as an auto track grows no further than its room.
            if css
                .height
                .is_some_and(|height| matches!(height, Len::Px(_)))
            {
                row = row.min_h(px(0.));
            }
        }
        if let Some(justify) = css.justify_content {
            row.style().justify_content = Some(justify_of(justify));
        }
        gap(&mut row, None, css.column_gap, em);
        for track in &tracks {
            let cell = match nodes.next() {
                Some(node) => cell(node.into_any_element(), across, down),
                None => div(),
            };
            row = row.child(sized(cell, *track, em));
        }
        part = part.child(row);
    }
    part.children(over.into_iter().map(IntoElement::into_any_element))
}

/// A grid cell holding `child`, placed across and down in it.
fn cell(child: AnyElement, across: Align, down: Align) -> Div {
    match (across, down) {
        // A one-track grid stretches its item both ways.
        (Align::Stretch, Align::Stretch) => div().grid().grid_cols(1).child(child),
        (Align::Stretch, down) => div()
            .flex()
            .flex_col()
            .justify_content_of(down)
            .child(child),
        (across, Align::Stretch) => div()
            .flex()
            .flex_row()
            .justify_content_of(across)
            .child(child),
        (across, down) => {
            let mut cell = div().flex().flex_col().justify_content_of(down);
            cell.style().align_items = Some(align_of(across));
            cell.child(child)
        }
    }
}

trait JustifyOf {
    fn justify_content_of(self, align: Align) -> Self;
}

impl JustifyOf for Div {
    fn justify_content_of(mut self, align: Align) -> Self {
        self.style().justify_content = Some(justify_of(align));
        self
    }
}

/// A cell sized as its track.
fn sized(cell: Div, track: Track, em: f32) -> Div {
    match track {
        Track::Fr { share, min_zero } => {
            let mut cell = cell.flex_basis(px(0.));
            let style = cell.style();
            style.flex_grow = Some(share);
            style.flex_shrink = Some(1.);
            if min_zero {
                cell = cell.min_w(px(0.));
            }
            cell
        }
        Track::Fixed(len) => match len {
            Len::Percent(share) => cell.w(relative(share)).flex_none(),
            len => cell.w(px(len.px(em).unwrap_or(0.))).flex_none(),
        },
        Track::UpTo(most) => cell
            .flex_1()
            .flex_basis(px(0.))
            .min_w(px(0.))
            .max_w(px(most)),
        Track::Content => cell.flex_none(),
    }
}

/// How a node sits among its siblings in a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    /// Words, or an inline element of words alone: part of a run of text.
    Text,
    /// A box that sits in a line: an inline block or flex, a component among words.
    Inline,
    Block,
}

/// How `node` sits in a block whose other nodes are `nodes`: a component is inline among words or in an inline
/// element, and a block otherwise.
fn level(node: &Node, among_words: bool, at: &Scope) -> Level {
    match node.value() {
        Some(Value::String(_) | Value::Number(_)) => Level::Text,
        Some(Value::Element(element)) if element.is_html() => {
            if &*element.name == "br" {
                return Level::Text;
            }
            let read = read(element, at);
            let display = read.css.display.unwrap_or(Display::Inline);
            if display == Display::Inline
                && !read.css.boxed()
                && read.styles.is_empty()
                && !(&*element.name == "a" && element.props.get("href").is_some())
                && words_only(element, at)
            {
                Level::Text
            } else if display.inline() {
                Level::Inline
            } else {
                Level::Block
            }
        }
        Some(Value::Element(element)) if is_inline(element) => Level::Inline,
        // A component whose root the web lays out as a block is one, even among words.
        Some(Value::Element(element)) if element.display.is_some() => Level::Block,
        _ if among_words => Level::Inline,
        _ => Level::Block,
    }
}

/// Whether an element is inline-level on the web: an HTML element by its display, a kit component by its root's
/// ([`is_inline`]). A story's own component is drawn as what it renders, each of which is asked in its turn.
pub fn inline_level(element: &Element, at: &Scope) -> bool {
    match &element.kind {
        ElementKind::Html => read(element, at)
            .css
            .display
            .unwrap_or(Display::Inline)
            .inline(),
        ElementKind::Component(_) => is_inline(element),
        ElementKind::Local(_) => false,
    }
}

/// What of a kit component's root's CSS places it, as the export found it.
fn placing_css(element: &Element, at: &Scope) -> Css {
    let mut css = Css::default();
    if let Some(placing) = &element.placing {
        let drawing = at.drawing();
        let var = |name: &str| at.var(name);
        css.read_text(
            placing,
            &Reading {
                theme: drawing.appearance.tokens(),
                var: &var,
                viewport: (
                    f32::from(drawing.frame.viewport.width),
                    f32::from(drawing.frame.viewport.height),
                ),
            },
        );
    }
    css
}

/// A component's root as the class of the element it stands directly in has it: in a box of that, which it fills.
pub fn within(drawn: AnyElement, said: &str, at: &Scope) -> AnyElement {
    let drawing = at.drawing();
    let var = |name: &str| at.var(name);
    let mut css = Css::default();
    css.read_text(
        said,
        &Reading {
            theme: drawing.appearance.tokens(),
            var: &var,
            viewport: (
                f32::from(drawing.frame.viewport.width),
                f32::from(drawing.frame.viewport.height),
            ),
        },
    );
    (css.apply_box(div(), 16.).flex().flex_col())
        .child(div().flex_1().min_h_0().flex().flex_col().child(drawn))
        .into_any_element()
}

/// The box an inline-level element sits in where a component lays it out ([`super::draw`]), as wide as it is: with what
/// of its root's CSS places it among its parent's children (how it grows and aligns in a flex parent, how wide it is),
/// so a flex parent places it as it would its root. An HTML element's is its own CSS; a kit component's, its root's as
/// the export found it (`placing`).
pub fn placing(element: &Element, at: &Scope, window: &Window) -> Div {
    let css = match &element.kind {
        ElementKind::Html => read(element, at).css,
        _ => placing_css(element, at),
    };
    let item = Css {
        grow: css.grow,
        shrink: css.shrink,
        basis: css.basis,
        align_self: css.align_self,
        width: css.width,
        min_width: css.min_width,
        max_width: css.max_width,
        ..Css::default()
    };
    let em = f32::from(window.text_style().font_size.to_pixels(window.rem_size()));
    item.apply_box(div().flex(), em)
}

/// Whether an element is a kit component whose root is inline-level on the web (`inline-flex`, `inline-block`, an
/// inline `svg`), so it lies in a line as wide as it is: as the export found its root's display, or, where it
/// couldn't follow it, as its area registered it (`Registry::inline`).
pub fn is_inline(element: &Element) -> bool {
    match &element.display {
        Some(display) => display.starts_with("inline"),
        None => element
            .module()
            .is_some_and(|module| registry().is_inline(module, &element.name)),
    }
}

/// Whether an inline element holds only words and inline elements of words.
fn words_only(element: &Element, at: &Scope) -> bool {
    Props::new(&element.props, at.clone())
        .nodes("children")
        .iter()
        .all(|node| level(node, true, at) == Level::Text)
}

/// A block: its nodes as blocks, with each run of words and inline boxes among them as a line.
fn block(part: Div, css: &Css, nodes: Vec<Node>, at: &Scope, em: f32, window: &mut Window) -> Div {
    if nodes.is_empty() {
        return part;
    }
    let inline_element = css.display.unwrap_or(Display::Inline).inline();
    let among_words = inline_element
        || nodes
            .iter()
            .any(|node| node.text().is_some_and(|text| !text.trim().is_empty()));
    let levels: Vec<Level> = nodes
        .iter()
        .map(|node| level(node, among_words, at))
        .collect();
    // The style its words are set in: what it inherits, and its own.
    let mut own = window.text_style();
    let probe = &mut css.apply_text(div(), em);
    own.refine(probe.text_style());
    let size = em;

    if levels.iter().all(|level| *level == Level::Text) {
        // One text of several looks.
        if let Some(text) = text_of(&nodes, &own, size) {
            return part.child(text);
        }
        return line(part, css, nodes, size);
    }
    if levels.iter().all(|level| *level != Level::Block) {
        return line(part, css, nodes, size);
    }
    // Blocks, and runs of inline content between them as lines of their own.
    let mut run: Vec<Node> = Vec::new();
    let mut children: Vec<AnyElement> = Vec::new();
    let flush = |run: &mut Vec<Node>, children: &mut Vec<AnyElement>| {
        let nodes = std::mem::take(run);
        if !nodes.iter().all(blank) {
            children.push(line(div(), css, nodes, size).into_any_element());
        }
    };
    for (node, level) in nodes.into_iter().zip(levels) {
        if level == Level::Block {
            flush(&mut run, &mut children);
            children.push(node.into_any_element());
        } else {
            run.push(node);
        }
    }
    flush(&mut run, &mut children);
    part.children(children)
}

/// A line of words and inline boxes, as one inline formatting context (`althar_kit::text::inline`): the words and
/// the inline elements among them flow and break as Chromium's do, each inline element with its own box, and
/// anything else (an inline block or flex, a component) stands in the line as a box on its baseline.
fn line(part: Div, css: &Css, nodes: Vec<Node>, size: f32) -> Div {
    let mut inline = Inline::new();
    if let Some(indent) = css.text_indent.and_then(|indent| indent.px(size)) {
        inline = inline.text_indent(px(indent));
    }
    if let Some(white_space) = css.white_space {
        inline = inline.white_space(white_space);
    }
    if let Some(word_break) = css.word_break {
        inline = inline.word_break(word_break);
    }
    part.child(flow(inline, nodes, size))
}

/// Puts nodes into an inline formatting context: words as text, an inline element of words as a span of them, the
/// rest as boxes.
fn flow(mut inline: Inline, nodes: Vec<Node>, size: f32) -> Inline {
    for node in nodes {
        if let Some(text) = node.text() {
            inline = inline.text(match node.scope().case() {
                Some(case) => case.of(&text).to_string(),
                None => text.to_string(),
            });
            continue;
        }
        // The kit's code among words is a span of their lines, its chip on each line it takes.
        if let Some(element) = (node.element())
            .filter(|element| !element.is_html() && is_inline(element) && &*element.name == "Code")
        {
            let theme = node.scope().drawing().appearance.tokens();
            let children = Props::new(&element.props, node.scope().clone()).nodes("children");
            inline = flow(
                inline.open(Code::span(px(size), theme)),
                children,
                size * 0.88,
            )
            .close();
            continue;
        }
        if let Some((span, words, own_size)) = card_over_words(&node, size) {
            inline = flow(inline.open(span), words, own_size).close();
            continue;
        }
        let Some(element) = node.element().filter(|element| element.is_html()) else {
            // A kit component is a box in the line, where the export says its root's `vertical-align` has it, or, with
            // nothing said, where its own element does.
            let align = node
                .element()
                .and_then(|element| placing_css(element, node.scope()).vertical_align);
            let mut atom = Atom::new(node);
            if let Some(align) = align {
                atom = atom.vertical_align(align.of(size, size * 1.2));
            }
            inline = inline.atom_with(atom);
            continue;
        };
        if &*element.name == "br" {
            inline = inline.line_break();
            continue;
        }
        let read = read(element, node.scope());
        // An inline element of words is a span of them, with its own box where it has one (a `code`'s ground): a
        // link of words too, whose words break as the line's do, with what carries its role laid round its lines.
        let link = &*element.name == "a" && element.props.get("href").is_some();
        let spans = read.css.display.unwrap_or(Display::Inline) == Display::Inline
            && read.styles.is_empty()
            && words_only(element, node.scope());
        let own_size = read.css.font_px(size);
        if !spans {
            let mut atom = Atom::new(node);
            if let Some(align) = read.css.vertical_align {
                atom = atom.vertical_align(align.of(own_size, own_size * 1.2));
            }
            inline = inline.atom_with(atom);
            continue;
        }
        let mut span = read
            .css
            .apply_text(read.css.apply_box(Span::new(), own_size), own_size);
        if let Some(align) = read.css.vertical_align {
            span = span.vertical_align(align.of(own_size, own_size * 1.2));
        }
        if let Some(white_space) = read.css.white_space {
            span = span.white_space(white_space);
        }
        if let Some(word_break) = read.css.word_break {
            span = span.word_break(word_break);
        }
        let mut inner = node.scope().clone();
        if let Some(case) = read.css.case {
            inner = inner.with_case(case);
        }
        let children = Props::new(&element.props, inner.clone()).nodes("children");
        if link {
            // Its role and name, as Chromium's tree has them, on the box the line gives it (`Span::host`).
            span = span.host(accessible(div().size_full(), "a", element, &inner, None));
        }
        inline = flow(inline.open(span), children, own_size).close();
    }
    inline
}

/// A hover card round a link of words (`<HoverCard …><a href>[1]</a></HoverCard>`): the link's words are the line's, as
/// its own element is on the web, with what opens the card laid over them.
fn card_over_words(node: &Node, size: f32) -> Option<(Span, Vec<Node>, f32)> {
    let card =
        (node.element()).filter(|element| !element.is_html() && &*element.name == "HoverCard")?;
    let props = Props::new(&card.props, node.scope().clone());
    let held = props.nodes("children").into_iter().next()?;
    let link = held.element().filter(|element| {
        &*element.name == "a" && focusable(element) && words_only(element, held.scope())
    })?;
    let read = read(link, held.scope());
    let own_size = read.css.font_px(size);
    let words = Props::new(&link.props, held.scope().clone()).nodes("children");
    let span = (read.css).apply_text(read.css.apply_box(Span::new(), own_size), own_size);
    let opener = OpenWith(Box::new(move |opening| {
        let slotted = Slotted::from(&opening);
        let slotted = Slotted {
            focus: slotted.focus.map(|focus| focus.tab_stop(true)),
            ..slotted
        };
        let link = held.element().expect("a link");
        let over = accessible(div().size_full(), "a", link, held.scope(), Some(slotted));
        (over, true)
    }));
    let over = div().size_full().child(opened_by(&props, opener));
    Some((span.host(over), words, own_size))
}

/// Words and inline elements of words as one text, each piece in its own look; `None` where a piece's size or font
/// differs from the rest, which one text can't draw: each font has a line's leading halved round it its own way.
fn text_of(nodes: &[Node], own: &TextStyle, size: f32) -> Option<AnyElement> {
    let mut pieces = Vec::new();
    pieces_of(nodes, own, size, &mut pieces)?;
    // A block's first and last spaces aren't drawn.
    if let Some((first, _)) = pieces.first_mut() {
        *first = first.trim_start().to_owned();
    }
    if let Some((last, _)) = pieces.last_mut() {
        *last = last.trim_end().to_owned();
    }
    styled(pieces)
}

fn styled(pieces: Vec<(String, TextStyle)>) -> Option<AnyElement> {
    let pieces: Vec<(String, TextStyle)> = pieces
        .into_iter()
        .filter(|(text, _)| !text.is_empty())
        .collect();
    if pieces.is_empty() {
        return Some(div().into_any_element());
    }
    let text: String = pieces.iter().map(|(text, _)| text.as_str()).collect();
    let runs: Vec<TextRun> = pieces
        .iter()
        .map(|(text, style)| style.to_run(text.len()))
        .collect();
    Some(
        StyledText::new(SharedString::from(text))
            .with_runs(runs)
            .into_any_element(),
    )
}

/// The pieces of a run of words, each with its look.
fn pieces_of(
    nodes: &[Node],
    style: &TextStyle,
    size: f32,
    pieces: &mut Vec<(String, TextStyle)>,
) -> Option<()> {
    for node in nodes {
        if let Some(text) = node.text() {
            let text = collapse(&text);
            let text = match node.scope().case() {
                Some(case) => case.of(&text).to_string(),
                None => text,
            };
            pieces.push((text, style.clone()));
            continue;
        }
        let element = node.element()?;
        if &*element.name == "br" {
            pieces.push(("\n".into(), style.clone()));
            continue;
        }
        let read = read(element, node.scope());
        let own_size = read.css.font_px(size);
        if (own_size - size).abs() > 0.01 {
            return None;
        }
        let mut own = style.clone();
        let probe = &mut read.css.apply_text(div(), own_size);
        own.refine(probe.text_style());
        if own.font_family != style.font_family {
            return None;
        }
        let mut inner = node.scope().clone();
        if let Some(case) = read.css.case {
            inner = inner.with_case(case);
        }
        let children = Props::new(&element.props, inner).nodes("children");
        pieces_of(&children, &own, size, pieces)?;
    }
    Some(())
}

/// An `svg`: its box, from its `width` and `height` (or its `viewBox`), with its `rect`s and `text`s drawn where
/// they are; what else it draws isn't.
fn svg(part: Div, element: &Element, at: &Scope) -> Div {
    let props = &element.props;
    let number = |value: Option<&Value>| match value? {
        Value::Number(number) => Some(*number as f32),
        Value::String(text) => text.trim_end_matches("px").parse().ok(),
        _ => None,
    };
    let view: Vec<f32> = props
        .get("viewBox")
        .and_then(Value::str)
        .map(|view| {
            view.split_whitespace()
                .filter_map(|part| part.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let width = number(props.get("width"))
        .or(view.get(2).copied())
        .unwrap_or(300.);
    let height = number(props.get("height"))
        .or(view.get(3).copied())
        .unwrap_or(150.);
    let mut part = part.relative().w(px(width)).h(px(height)).flex_none();
    let mut stack: Vec<Value> = props.get("children").cloned().into_iter().collect();
    let mut shapes = Vec::new();
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(items) => stack.extend(items.iter().rev().cloned()),
            Value::Element(shape) => match &*shape.name {
                "g" | "Fragment" => stack.extend(shape.props.get("children").cloned()),
                "rect" | "text" => shapes.push(shape),
                _ => {}
            },
            _ => {}
        }
    }
    let colour = |value: Option<&Value>| {
        let text = value?.str()?;
        let mut css = Css::default();
        let var = |_: &str| None;
        css.declare(
            "color",
            text,
            &Reading {
                theme: at.drawing().appearance.tokens(),
                var: &var,
                viewport: (0., 0.),
            },
        );
        css.colour
    };
    for shape in shapes {
        let props = &shape.props;
        let x = number(props.get("x")).unwrap_or(0.);
        let y = number(props.get("y")).unwrap_or(0.);
        if &*shape.name == "rect" {
            let mut rect = div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(number(props.get("width")).unwrap_or(0.)))
                .h(px(number(props.get("height")).unwrap_or(0.)))
                .rounded(px(number(props.get("rx")).unwrap_or(0.)));
            if let Some(fill) = colour(props.get("fill")) {
                rect = rect.bg(fill);
            }
            part = part.child(rect);
        } else {
            let size = number(props.get("fontSize")).unwrap_or(16.);
            let mut words = String::new();
            if let Some(children) = props.get("children") {
                words_of(children, &mut words);
            }
            // `y` is the baseline: the line box's top is about an ascent above it.
            let mut text = div()
                .absolute()
                .left(px(x))
                .top(px(y - size * 0.97))
                .text_size(px(size))
                .whitespace_nowrap()
                .line_height(line_height_normal())
                .child(words);
            if let Some(fill) = colour(props.get("fill")) {
                text = text.text_color(fill);
            }
            if let Some(weight) = number(props.get("fontWeight")) {
                text = text.font_weight(gpui_kit::FontWeight(weight));
            }
            part = part.child(text);
        }
    }
    part
}
