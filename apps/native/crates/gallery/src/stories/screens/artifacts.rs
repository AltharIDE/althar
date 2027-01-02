//! `screens/Artifacts`: `<Artifacts canvases onOpen onSaveTo? onDownload? onSeen? onDelete? layout? onLayout? filter?
//! onFilter? loading? unanswered? error? />`.

use althar_kit_screens::artifacts::{ArtifactRow, Artifacts};
use gpui_kit::{AnyElement, App, IntoElement, Window};
use serde_json::json;

use crate::tree::{Handler, Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/screens/Artifacts/Artifacts.tsx",
        "Artifacts",
        artifacts,
    );
}

fn artifacts(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let calls = |on: Handler| {
        move |row: &ArtifactRow, _: &mut Window, _: &mut App| {
            on.call(json!({ "id": row.id.to_string(), "title": row.title.to_string() }))
        }
    };
    let mut view = Artifacts::new(props.id(), props.de());
    if let Some(on) = props.handler("onOpen") {
        view = view.on_open(calls(on));
    }
    if let Some(on) = props.handler("onSaveTo") {
        view = view.on_save_to(calls(on));
    }
    if let Some(on) = props.handler("onDownload") {
        view = view.on_download(calls(on));
    }
    if let Some(on) = props.handler("onSeen") {
        view = view.on_seen(calls(on));
    }
    if let Some(on) = props.handler("onDelete") {
        view = view.on_delete(calls(on));
    }
    view.into_any_element()
}
