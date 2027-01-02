//! `thread/Reviewer/FindingNote`: `<FindingNote finding current? onPick? />`.

use althar_kit_reads::finding_note::{FindingNote, FindingNoteProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Reviewer/FindingNote.tsx",
        "FindingNote",
        finding_note,
    );
}

fn finding_note(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut note = FindingNote::new(props.id(), props.de::<FindingNoteProps>());
    if let Some(handler) = props.handler("onPick") {
        note = note.on_pick(move |id, _, _| handler.call((id.to_string(),)));
    }
    note.into_any_element()
}
