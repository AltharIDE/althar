//! `setup/ProjectNotes`: `<ProjectNotes notes onEdit? onRemove limit? error? headingLevel? />`, and its stories'
//! `Kept`, which keeps the notes as a consumer does: one changed or taken away shows at once.

use althar_kit_setup::project_notes::{KeptNote, ProjectNotes, ProjectNotesProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/ProjectNotes/ProjectNotes.tsx";
const STORIES: &str = "src/setup/ProjectNotes/ProjectNotes.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "ProjectNotes", |props, _, _| {
        notes(props, props.de::<ProjectNotesProps>()).into_any_element()
    });
    registry.local(STORIES, "Kept", kept);
}

/// The component with the story's handlers.
fn notes(props: &Props, given: ProjectNotesProps) -> ProjectNotes {
    let mut notes = ProjectNotes::new(props.id(), given);
    if let Some(on) = props.handler("onEdit") {
        notes = notes.on_edit(move |id, body, _, _| on.call((id.to_string(), body.to_string())));
    }
    if let Some(on) = props.handler("onRemove") {
        notes = notes.on_remove(move |id, _, _| on.call([id.to_string()]));
    }
    notes
}

fn kept(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let given = props.de::<ProjectNotesProps>();
    let held = window.use_keyed_state((props.id(), "kept"), cx, |_, _| given.notes.clone());
    let now: Vec<KeptNote> = held.read(cx).clone();
    let (on_edit, on_remove) = (props.handler("onEdit"), props.handler("onRemove"));
    let editable = on_edit.is_some();
    let (edited, removed) = (held.clone(), held);
    let mut notes = ProjectNotes::new(
        props.id(),
        ProjectNotesProps {
            notes: now,
            ..given
        },
    )
    .on_remove(move |id, window, cx| {
        if let Some(on) = &on_remove {
            on.call([id.to_string()]);
        }
        removed.update(cx, |notes, _| notes.retain(|note| note.id != *id));
        window.refresh();
    });
    if editable {
        notes = notes.on_edit(move |id, body, window, cx| {
            if let Some(on) = &on_edit {
                on.call((id.to_string(), body.to_string()));
            }
            edited.update(cx, |notes, _| {
                for note in notes.iter_mut().filter(|note| note.id == *id) {
                    note.body = body.clone();
                }
            });
            window.refresh();
        });
    }
    notes.into_any_element()
}
