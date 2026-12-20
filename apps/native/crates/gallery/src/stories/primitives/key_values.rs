//! `primitives/KeyValues`: `<KeyValues items={[[key, value], …]} keyWidth? />`.

use althar_kit::primitives::KeyValues;
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window, div, prelude::*};

use crate::tree::{Node, Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/KeyValues/KeyValues.tsx",
        "KeyValues",
        key_values,
    );
}

fn key_values(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    // Each item is a pair, `[key, value]`: the key's words, and the value as a node.
    let items = props
        .list("items")
        .into_iter()
        .filter_map(|pair| {
            let [key, value] = pair.value().array()? else {
                return None;
            };
            let key = SharedString::from(key.str().unwrap_or_default().to_owned());
            let value = div()
                .children(Node::flatten(value, &pair.scope().child(1)))
                .into_any_element();
            Some((key, value))
        })
        .collect::<Vec<_>>();
    let mut list = KeyValues::new(items);
    if let Some(width) = props.f32("keyWidth") {
        list = list.key_width(width);
    }
    list.into_any_element()
}
