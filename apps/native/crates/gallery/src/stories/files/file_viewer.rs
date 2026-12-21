//! `files/FileViewer`: the stories' `FilePanel`: a file in the side panel, as it opens.

use althar_kit_files::{FilePanel, FilePanelProps, FileViewerProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

use super::viewed::readers_of;

pub fn register(registry: &mut Registry) {
    registry.component("src/files/FilePanel/FilePanel.tsx", "FilePanel", file_panel);
}

fn file_panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let close = props.handler("onClose");
    let mut panel = FilePanel::new(
        props.id(),
        FilePanelProps {
            path: props.text("path").to_string(),
            viewed: FileViewerProps {
                file: props.get("file"),
                before: props.get("before"),
                unopened: props.bool("unopened"),
            },
        },
        move |_, _| {
            if let Some(close) = &close {
                close.call(());
            }
        },
    )
    .readers(readers_of(props.story()));
    if let Some(open) = props.handler("onOpen") {
        panel = panel.on_open(move |_, _| open.call(()));
    }
    if let Some(link) = props.handler("onLink") {
        panel = panel.on_link(move |url, _, _| link.call(url.to_owned()));
    }
    props.placed(panel).into_any_element()
}
