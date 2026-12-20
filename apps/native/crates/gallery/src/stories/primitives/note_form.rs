//! `primitives/NoteForm`: `<NoteForm onSubmit onCancel defaultValue? pending? text?>`.

use althar_kit::primitives::{NoteForm, NoteFormText};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/NoteForm/NoteForm.tsx",
        "NoteForm",
        note_form,
    );
}

fn note_form(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let (submit, cancel) = (props.handler("onSubmit"), props.handler("onCancel"));
    let mut form = NoteForm::new(
        props.id(),
        move |note, _, _| {
            if let Some(on) = &submit {
                on.call([note.to_string()]);
            }
        },
        move |_, _| {
            if let Some(on) = &cancel {
                on.call(());
            }
        },
    )
    .pending(props.bool("pending"))
    .text(props.get::<NoteFormText>("text").unwrap_or_default());
    if let Some(value) = props.str("defaultValue") {
        form = form.default_value(value.to_owned());
    }
    form.into_any_element()
}
