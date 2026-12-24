//! `primitives/Select`: `<Select label? options value placeholder? disabled? variant? width? defaultOpen? onChange>`.

use althar_kit::primitives::{Select, SelectProps};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Select/Select.tsx", "Select", select);
}

fn select(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut given = props.de::<SelectProps>();
    // Beside a field its story types in (`returnFocus={() => false}`): the story keeps the choice, and gives the field
    // focus once one is made.
    let beside = props.handler("returnFocus").map(|_| {
        let mut fields = props.scope().drawing().fields.borrow_mut();
        let field = fields.entry("Note".into());
        field.or_insert_with(|| cx.focus_handle()).clone()
    });
    // Kept by the story's own component where it holds the choice.
    let held = match &beside {
        Some(_) => {
            let first = given.value.clone();
            let key = (props.id(), SharedString::from("held value"));
            Some(window.use_keyed_state(key, cx, |_, _| first))
        }
        None => props.held("value", "onChange", window, cx),
    };
    if let Some(value) = held.as_ref().and_then(|held| held.read(cx).clone()) {
        given.value = Some(value);
    }
    let mut select =
        Select::new(props.id(), given.options.clone(), given.value.clone()).props(given);
    if let Some(on) = props.handler("onChange") {
        select = select.on_change(move |value, window, cx| {
            on.call([value.to_string()]);
            if let Some(held) = &held {
                held.update(cx, |held, _| *held = Some(value.clone()));
                window.refresh();
            }
            if let Some(field) = beside.clone() {
                window.defer(cx, move |window, cx| field.focus(window, cx));
            }
        });
    }
    if props.handler("returnFocus").is_some() {
        select = select.return_focus(|_| false);
    }
    if let Some(on) = props.handler("onOpenChange") {
        select = select.on_open_change(move |open, _, _| on.call([open]));
    }
    select.into_any_element()
}
