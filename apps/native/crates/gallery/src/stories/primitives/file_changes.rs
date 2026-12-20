//! `primitives/FileChanges`: `<FileChanges files most? onOpen? />`, `<Delta add? del? />` and `<DiffStat add del />`.

use althar_kit::primitives::{ChangedFile, Delta, DiffStat, FileChanges};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/primitives/FileChanges/FileChanges.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "FileChanges", file_changes);
    registry.component(MODULE, "Delta", delta);
    registry.component(MODULE, "DiffStat", diff_stat);
}

fn file_changes(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut changes = FileChanges::new(
        props.id(),
        props.get::<Vec<ChangedFile>>("files").unwrap_or_default(),
    );
    if let Some(most) = props.get::<u32>("most") {
        changes = changes.most(most);
    }
    if let Some(on_open) = props.handler("onOpen") {
        changes = changes.on_open(move |path, _, _| on_open.call(path.to_string()));
    }
    changes.into_any_element()
}

fn delta(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut delta = Delta::new();
    if let Some(add) = props.get::<u32>("add") {
        delta = delta.added(add);
    }
    if let Some(del) = props.get::<u32>("del") {
        delta = delta.removed(del);
    }
    delta.into_any_element()
}

fn diff_stat(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    DiffStat::new(
        props.get::<u32>("add").unwrap_or(0),
        props.get::<u32>("del").unwrap_or(0),
    )
    .into_any_element()
}
