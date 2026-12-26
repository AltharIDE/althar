//! `thread/FileArtifact`: `<FileArtifact path source? kind size? lines? body? table? counting? loading? error? shows?
//! preview? onOpen? />`.

use althar_kit_thread::file_artifact::{FileArtifact, FileArtifactProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/FileArtifact/FileArtifact.tsx",
        "FileArtifact",
        file_artifact,
    );
}

fn file_artifact(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut file = FileArtifact::new(props.id(), props.de::<FileArtifactProps>());
    if let Some(open) = props.handler("onOpen") {
        file = file.on_open(move |_, _| open.call(()));
    }
    file.into_any_element()
}
