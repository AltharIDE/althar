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

fn check_list(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut list = CheckList::new(
        props.id(),
        props.get::<Vec<CheckItem>>("items").unwrap_or_default(),
        props.get::<Vec<SharedString>>("value").unwrap_or_default(),
    )
    .disabled(props.bool("disabled"))
    .keep_one(props.bool("keepOne"));
    if let Some(label) = props.str("label") {
        list = list.label(SharedString::from(label.to_owned()));
    }
    if let Some(on_change) = props.handler("onChange") {
        list = list.on_change(move |value, _, _| on_change.call(value));
    }
    list.into_any_element()
}
