//! `packages/ui/src/foundations`' stories, whose components are `althar_kit::foundations`': how each component is made
//! from a story's props, in a module of its own beside this one (`<component>.rs`, its `register` called here), and the
//! CSS-module classes, local components and stories drawn by hand they need (crates/kit/PORTING.md, "How the gallery
//! draws a story").

pub mod halftone_mark;
pub mod icon;
pub mod light;
pub mod logo;
pub mod marks;
pub mod project_mark;
pub mod scrollbars;
pub mod tokens;

use std::rc::Rc;

use althar_kit::theme::colour;
use althar_tokens as tokens_;
use gpui_kit::{AnyElement, Hsla, IntoElement, ParentElement, Styled, div};

use crate::{
    data::{Element, ElementKind, Value},
    tree::{Content, Node, Props, Registry},
};

pub fn register(registry: &mut Registry) {
    halftone_mark::register(registry);
    icon::register(registry);
    light::register(registry);
    logo::register(registry);
    marks::register(registry);
    project_mark::register(registry);
    scrollbars::register(registry);
    tokens::register(registry);
}

/// A colour as a story's CSS writes one for a custom property: `#rrggbb`, or `var(--token)` through what is set above
/// and the theme.
pub fn colour_of(props: &Props, value: &str) -> Option<Hsla> {
    let value = value.trim();
    if let Some(name) = value
        .strip_prefix("var(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let name = name.trim();
        return match props.var(name) {
            Some(set) => colour_of(props, &set),
            None => match props.theme().get(name)? {
                tokens_::Value::Colour(rgba) => Some(colour(rgba)),
                _ => None,
            },
        };
    }
    let hex = value.strip_prefix('#')?;
    let rgb = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some(colour(tokens_::Rgba::hex(rgb))),
        _ => None,
    }
}

/// Whether the element's `className` names `class` (`src/…/Logo.stories.module.css#onInk`).
pub fn has_class(props: &Props, class: &str) -> bool {
    props
        .str("className")
        .is_some_and(|names| names.split_whitespace().any(|name| name == class))
}

/// A local component drawn from its first render, as the gallery draws one, with a rule its stories' CSS module sets on
/// what is inside one of its classes (`.type p { margin: 0 }`), which a class's declarations can't say: each element
/// `tag` inside an element of `class` is given `declarations` as its own style.
pub fn local_with(
    props: &Props,
    name: &str,
    class: &str,
    tag: &str,
    declarations: &[(&str, &str)],
) -> AnyElement {
    local_rewritten(props, name, |renders| {
        with_rule(renders, class, tag, declarations, false)
    })
}

/// A local component drawn from its first render, as the gallery draws one, rewritten first by `rewrite`.
pub fn local_rewritten(
    props: &Props,
    name: &str,
    rewrite: impl FnOnce(&Value) -> Value,
) -> AnyElement {
    let Content::Tree(tree) = &props.scope().drawing().content else {
        return div().into_any_element();
    };
    let Some(renders) = renders_of(tree, name) else {
        return div().into_any_element();
    };
    let renders = rewrite(&renders);
    let mut nodes = Node::flatten(&renders, &props.scope().child(name));
    match nodes.len() {
        1 => nodes.remove(0).into_any_element(),
        _ => div().flex().children(nodes).into_any_element(),
    }
}

/// The first render of the local component `name`, wherever it is in the story's tree.
fn renders_of(value: &Value, name: &str) -> Option<Value> {
    match value {
        Value::Element(element) => match &element.kind {
            ElementKind::Local(Some(renders)) if &*element.name == name => Some(renders.clone()),
            ElementKind::Local(Some(renders)) => {
                renders_of(renders, name).or_else(|| renders_of(&element.props, name))
            }
            _ => renders_of(&element.props, name),
        },
        Value::Array(items) => items.iter().find_map(|item| renders_of(item, name)),
        Value::Object(entries) => entries.iter().find_map(|(_, item)| renders_of(item, name)),
        _ => None,
    }
}

fn with_rule(
    value: &Value,
    class: &str,
    tag: &str,
    declarations: &[(&str, &str)],
    inside: bool,
) -> Value {
    match value {
        Value::Element(element) if element.kind == ElementKind::Html => {
            let classed = element
                .props
                .get("className")
                .and_then(Value::str)
                .is_some_and(|names| names.split_whitespace().any(|name| name == class));
            let mut props: Vec<(Rc<str>, Value)> = element
                .props
                .entries()
                .map(|entries| {
                    entries
                        .iter()
                        .map(|(key, item)| match &**key {
                            "children" => (
                                key.clone(),
                                with_rule(item, class, tag, declarations, inside || classed),
                            ),
                            _ => (key.clone(), item.clone()),
                        })
                        .collect()
                })
                .unwrap_or_default();
            if inside && &*element.name == tag {
                // The rule comes before the element's own style, which wins where both say something.
                let mut style: Vec<(Rc<str>, Value)> = declarations
                    .iter()
                    .map(|(key, item)| (Rc::from(*key), Value::String(Rc::from(*item))))
                    .collect();
                let own = props.iter().position(|(key, _)| &**key == "style");
                if let Some(own) = own
                    && let Some(entries) = props[own].1.entries()
                {
                    style.retain(|(key, _)| !entries.iter().any(|(own, _)| own == key));
                    style.extend(entries.iter().cloned());
                }
                let style = Value::object(style);
                match own {
                    Some(own) => props[own].1 = style,
                    None => props.push(("style".into(), style)),
                }
            }
            Value::Element(Rc::new(Element {
                name: element.name.clone(),
                kind: element.kind.clone(),
                props: Value::object(props),
                display: element.display.clone(),
                placing: element.placing.clone(),
            }))
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| with_rule(item, class, tag, declarations, inside))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The tree with each element of `class` holding its first child and then a box of `style` holding the rest: what a
/// grid cell spanning its rows (`grid-row: span 2`) beside a column of the others draws, for the gallery's grid, which
/// places one node a cell.
pub fn rest_boxed(value: &Value, class: &str, style: &[(&str, &str)]) -> Value {
    match value {
        Value::Element(element) if element.kind == ElementKind::Html => {
            let classed = element
                .props
                .get("className")
                .and_then(Value::str)
                .is_some_and(|names| names.split_whitespace().any(|name| name == class));
            let props: Vec<(Rc<str>, Value)> = element
                .props
                .entries()
                .map(|entries| {
                    entries
                        .iter()
                        .map(|(key, item)| match &**key {
                            "children" if classed => (key.clone(), boxed_after_first(item, style)),
                            "children" => (key.clone(), rest_boxed(item, class, style)),
                            _ => (key.clone(), item.clone()),
                        })
                        .collect()
                })
                .unwrap_or_default();
            Value::Element(Rc::new(Element {
                name: element.name.clone(),
                kind: element.kind.clone(),
                props: Value::object(props),
                display: element.display.clone(),
                placing: element.placing.clone(),
            }))
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| rest_boxed(item, class, style))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn boxed_after_first(children: &Value, style: &[(&str, &str)]) -> Value {
    let Some(items) = children.array() else {
        return children.clone();
    };
    let Some((first, rest)) = items.split_first() else {
        return children.clone();
    };
    let style = Value::object(
        style
            .iter()
            .map(|(key, item)| (Rc::from(*key), Value::String(Rc::from(*item))))
            .collect(),
    );
    let boxed = Value::Element(Rc::new(Element {
        name: "div".into(),
        kind: ElementKind::Html,
        props: Value::object(vec![
            ("style".into(), style),
            (
                "children".into(),
                Value::Array(rest.iter().cloned().collect()),
            ),
        ]),
        display: None,
        placing: None,
    }));
    Value::Array(Rc::from(vec![first.clone(), boxed]))
}
