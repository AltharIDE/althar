//! `primitives/Choices`: `<Choices label? options value layout? onChange>`, each option `{ value, title, note?,
//! picture?, disabled? }`.

use althar_kit::primitives::{ChoiceOption, Choices, ChoicesLayout};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Choices/Choices.tsx", "Choices", choices);
}

fn choices(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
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
    // Kept by the story's own component where it holds the choice.
    let held = props.held("value", "onChange", window, cx);
    let value = match &held {
        Some(held) => held.read(cx).clone(),
        None => props.str("value").map(|value| value.to_owned().into()),
    };
    let mut choices = Choices::new(props.id(), options, value)
        .layout(props.get::<ChoicesLayout>("layout").unwrap_or_default());
    if let Some(label) = props.str("label") {
        choices = choices.label(label.to_owned());
    }
    if let Some(on) = props.handler("onChange") {
        choices = choices.on_change(move |value, window, cx| {
            on.call([value.to_string()]);
            if let Some(held) = &held {
                held.update(cx, |held, _| *held = Some(value.clone()));
                window.refresh();
            }
        });
    }
    choices.into_any_element()
}
