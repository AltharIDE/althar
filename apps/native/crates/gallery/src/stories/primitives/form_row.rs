//! `primitives/FormRow`: `<FormRow label note? htmlFor?>{control}</FormRow>`.

use althar_kit::primitives::FormRow;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window, div};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/FormRow/FormRow.tsx", "FormRow", form_row);
}

fn form_row(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut control = props.children();
    let control = match control.len() {
        1 => control.remove(0),
        _ => div().children(control).into_any_element(),
    };
    let mut row = FormRow::new(props.id(), props.text("label"), control);
    let note = props.text("note");
    if !note.is_empty() {
        row = row.note(note);
    }
    row.into_any_element()
}
