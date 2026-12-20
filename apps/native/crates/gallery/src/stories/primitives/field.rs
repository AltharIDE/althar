//! `primitives/Field`: `<Field size? invalid? disabled? placeholder? defaultValue? aria-label? aria-describedby? />`,
//! `<FieldArea rows? …/>` and `<FieldError id>{words}</FieldError>`.

use althar_kit::primitives::{Field, FieldError, FieldProps};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Styled, Window};

use crate::{
    data::Value,
    tree::{Content, Props, Registry},
};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Field/Field.tsx", "Field", |props, _, _| {
        field(Field::new(props.id()), props)
    });
    registry.component(
        "src/primitives/Field/Field.tsx",
        "FieldArea",
        |props, _, _| field(Field::area(props.id()), props),
    );
    registry.component("src/primitives/Field/Field.tsx", "FieldError", field_error);
}

fn field(field: Field, props: &Props) -> AnyElement {
    let mut field = field.props(props.de::<FieldProps>());
    // `aria-describedby` points at the words elsewhere in the story that describe it.
    if let Some(words) = props
        .str("aria-describedby")
        .and_then(|id| words_of(props, id))
    {
        field = field.description(words);
    }
    // `style={{ flex: 1 }}`, which the stories give a field in a row of them.
    if props.at("style").and_then(|style| style.f32("flex")) == Some(1.) {
        field = field.flex_1();
    }
    field.into_any_element()
}

fn field_error(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    FieldError::new(props.id(), props.text("children")).into_any_element()
}

/// The words of the element in the story whose `id` is `id`.
fn words_of(props: &Props, id: &str) -> Option<SharedString> {
    let Content::Tree(tree) = &props.scope().drawing().content else {
        return None;
    };
    let element = find(tree, id)?;
    let words = Props::new(element, props.scope().clone()).text("children");
    (!words.is_empty()).then_some(words)
}

/// The props of the element under `value` whose `id` is `id`.
fn find<'a>(value: &'a Value, id: &str) -> Option<&'a Value> {
    match value {
        Value::Element(element) => {
            if element.props.get("id").and_then(Value::str) == Some(id) {
                return Some(&element.props);
            }
            element
                .props
                .entries()?
                .iter()
                .find_map(|(_, value)| find(value, id))
        }
        Value::Array(items) => items.iter().find_map(|item| find(item, id)),
        Value::Object(_) => value
            .entries()?
            .iter()
            .find_map(|(_, value)| find(value, id)),
        _ => None,
    }
}
