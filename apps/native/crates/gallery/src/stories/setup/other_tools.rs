//! `setup/OtherTools`: `<OtherTools tiles picked onPick defaultOpen? />`, and its stories' `Picking`, which keeps
//! what is picked as a consumer does, in a column 720px wide.
//!
//! A row's line and facts are `ReactNode`s the module styles by their tags (`.where code`, `.fact svg`): a `<code>`
//! and an `Icon` among them are made as the part's own elements, so its module reaches them.

use std::collections::HashSet;

use althar_kit::{
    css::El,
    foundations::{Icon, IconName},
};
use althar_kit_setup::{Bit, OtherToolTile, OtherTools, Said};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
};

use super::said;
use crate::tree::{Node, Props, Registry};

const MODULE: &str = "src/setup/OtherTools/OtherTools.tsx";
const STORIES: &str = "src/setup/OtherTools/OtherTools.stories.tsx";
const ICON: &str = "src/foundations/Icon/Icon.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "OtherTools", other_tools);
    registry.local(STORIES, "Picking", picking);
}

/// A line's nodes as the part lays them out, and its words as a screen reader hears them.
fn line(nodes: Vec<Node>) -> Option<(Said, String)> {
    if nodes.is_empty() {
        return None;
    }
    let mut heard: Vec<String> = Vec::new();
    if nodes.iter().all(|node| node.text().is_some()) {
        let words: String = nodes
            .iter()
            .filter_map(Node::text)
            .map(String::from)
            .collect();
        return Some((Said::Words(words.clone().into()), words));
    }
    let mut bits = Vec::with_capacity(nodes.len());
    for node in nodes {
        if let Some(words) = node.text() {
            heard.push(words.to_string());
            bits.push(Bit::Words(words));
        } else if node.is(ICON, "Icon")
            && let Some(props) = node.props()
            && let Some(name) = props.get::<IconName>("name")
        {
            let icon = Icon::new(name).size(props.f32("size").unwrap_or(14.));
            bits.push(Bit::Span(Box::new(El::new().tag("svg").styling(icon))));
        } else if node
            .element()
            .is_some_and(|element| &*element.name == "code")
            && let Some(props) = node.props()
        {
            let words = props.text("children");
            heard.push(words.to_string());
            bits.push(Bit::Span(Box::new(El::new().tag("code").text(words))));
        } else {
            bits.push(Bit::Inline(node.into_any_element()));
        }
    }
    Some((Said::Line(bits), heard.join(" ")))
}

/// The tiles of `tiles`, each row's line and facts drawn.
fn tiles(props: &Props) -> Vec<OtherToolTile> {
    props
        .list("tiles")
        .into_iter()
        .map(|row| {
            let mut tile: OtherToolTile = row.de();
            tile.fact = said(&row, "fact");
            for (group, given) in tile.groups.iter_mut().zip(row.list("groups")) {
                for (item, given) in group.items.iter_mut().zip(given.list("items")) {
                    let mut heard: Vec<String> = Vec::new();
                    if let Some((place, words)) = line(given.nodes("where")) {
                        item.place = Some(place);
                        heard.push(words);
                    }
                    for fact in given.list("facts") {
                        if let Some((fact, words)) = line(Node::flatten(fact.value(), fact.scope()))
                        {
                            item.facts.push(fact);
                            heard.push(words);
                        }
                    }
                    heard.retain(|words| !words.is_empty());
                    item.heard = Some(heard.join(" ").into());
                }
            }
            tile
        })
        .collect()
}

fn other_tools(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let picked: Vec<SharedString> = props.get("picked").unwrap_or_default();
    let mut tools = OtherTools::new(props.id(), tiles(props), picked);
    if let Some(open) = props.get::<SharedString>("defaultOpen") {
        tools = tools.default_open(open);
    }
    if let Some(heard) = props.handler("onPick") {
        tools = tools.on_pick(move |keys, on, _, _| {
            heard.call((keys.iter().map(ToString::to_string).collect::<Vec<_>>(), on))
        });
    }
    props.placed(tools).into_any_element()
}

/// `Picking`: what is picked kept, and told to the stories' `onPick`.
fn picking(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let first: HashSet<SharedString> = props
        .get::<Vec<SharedString>>("picked")
        .unwrap_or_default()
        .into_iter()
        .collect();
    let kept = window.use_keyed_state((id.clone(), "picked"), cx, |_, _| first);
    let picked = kept.read(cx).clone();
    let mut tools = OtherTools::new((id, "tools"), tiles(props), picked);
    if let Some(open) = props.get::<SharedString>("defaultOpen") {
        tools = tools.default_open(open);
    }
    let heard = props.handler("onPick");
    tools = tools.on_pick(move |keys, on, _, cx| {
        if let Some(heard) = &heard {
            heard.call((keys.iter().map(ToString::to_string).collect::<Vec<_>>(), on));
        }
        kept.update(cx, |picked, cx| {
            for key in keys {
                if on {
                    picked.insert(key.clone());
                } else {
                    picked.remove(key);
                }
            }
            cx.notify();
        });
    });
    div()
        .w(px(720.))
        .flex()
        .flex_col()
        .child(tools.min_w_0())
        .into_any_element()
}
