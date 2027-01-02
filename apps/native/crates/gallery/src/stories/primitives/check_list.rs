//! `primitives/CheckList`: `<CheckList label? items value onChange disabled? keepOne? />`.

use althar_kit::primitives::{CheckItem, CheckList};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/CheckList/CheckList.tsx",
        "CheckList",
        check_list,
    );
}

fn check_list(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    // Kept by the story's own component where it holds what is ticked.
    let held = props.held_as::<Vec<SharedString>>("value", "onChange", window, cx);
    let value = match &held {
        Some(held) => held.read(cx).clone(),
        None => props.get::<Vec<SharedString>>("value"),
    };
    let mut list = CheckList::new(
        props.id(),
        props.get::<Vec<CheckItem>>("items").unwrap_or_default(),
        value.unwrap_or_default(),
    )
    .disabled(props.bool("disabled"))
    .keep_one(props.bool("keepOne"));
    if let Some(label) = props.str("label") {
        list = list.label(SharedString::from(label.to_owned()));
    }
    if let Some(on_change) = props.handler("onChange") {
        list = list.on_change(move |value, window, cx| {
            if let Some(held) = &held {
                held.update(cx, |held, _| *held = Some(value.clone()));
                window.refresh();
            }
            on_change.call(value);
        });
    }
    list.into_any_element()
}
