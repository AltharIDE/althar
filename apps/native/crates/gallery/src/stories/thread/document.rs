//! `thread/Document`: `<Document title body shown? headingLevel? />`.

use althar_kit_thread::document::{Document, DocumentProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Document/Document.tsx", "Document", document);
}

fn document(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Document::new(props.id(), props.de::<DocumentProps>()).into_any_element()
}
