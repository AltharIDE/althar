//! `primitives/Select`: `<Select label? options value placeholder? disabled? variant? width? defaultOpen? onChange>`.

use althar_kit::primitives::{Select, SelectProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Select/Select.tsx", "Select", select);
}

fn select(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let given = props.de::<SelectProps>();
    let mut select =
        Select::new(props.id(), given.options.clone(), given.value.clone()).props(given);
    if let Some(on) = props.handler("onChange") {
        select = select.on_change(move |value, _, _| on.call([value.to_string()]));
    }
    if let Some(on) = props.handler("onOpenChange") {
        select = select.on_open_change(move |open, _, _| on.call([open]));
    }
    select.into_any_element()
}
