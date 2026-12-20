//! `primitives/Choices`: `<Choices label? options value layout? onChange>`, each option `{ value, title, note?,
//! picture?, disabled? }`.

use althar_kit::primitives::{ChoiceOption, Choices, ChoicesLayout};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Choices/Choices.tsx", "Choices", choices);
}

fn choices(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let options = props
        .list("options")
        .into_iter()
        .map(|option| {
            let mut choice = ChoiceOption::new(option.text("value"), option.text("title"))
                .disabled(option.bool("disabled"));
            if let Some(note) = option.str("note") {
                choice = choice.note(note.to_owned());
            }
            if let Some(picture) = option.node("picture") {
                choice = choice.picture(picture);
            }
            choice
        })
        .collect();
    let mut choices = Choices::new(
        props.id(),
        options,
        props.str("value").map(|value| value.to_owned().into()),
    )
    .layout(props.get::<ChoicesLayout>("layout").unwrap_or_default());
    if let Some(label) = props.str("label") {
        choices = choices.label(label.to_owned());
    }
    if let Some(on) = props.handler("onChange") {
        choices = choices.on_change(move |value, _, _| on.call([value.to_string()]));
    }
    choices.into_any_element()
}
