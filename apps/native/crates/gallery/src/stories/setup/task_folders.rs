//! `setup/TaskFolders`: `<TaskFolders wait onWait disk goes held onCleanUp? onRemove? onOpen? … />`. Its stories'
//! `Row` keeps the choice as Settings does: through the first render's setter, which `held` follows.

use althar_kit_setup::task_folders::{FolderWait, TaskFolders, TaskFoldersProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/TaskFolders/TaskFolders.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "TaskFolders", task_folders);
}

fn task_folders(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut data = props.de::<TaskFoldersProps>();
    let held = props.held("wait", "onWait", window, cx);
    if let Some(held) = &held
        && let Some(wait) = held.read(cx).as_ref()
        && let Some(wait) = FolderWait::ORDER
            .into_iter()
            .find(|one| one.as_str() == wait.as_ref())
    {
        data.wait = wait;
    }
    let mut row = TaskFolders::new(props.id(), data);
    let on_wait = props.handler("onWait");
    row = row.on_wait(move |wait, _, cx| match &held {
        Some(held) => held.update(cx, |held, cx| {
            *held = Some(wait.as_str().into());
            cx.notify();
        }),
        None => {
            if let Some(on) = &on_wait {
                on.call(wait.as_str());
            }
        }
    });
    if let Some(on) = props.handler("onCleanUp") {
        row = row.on_clean_up(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onRemove") {
        row = row.on_remove(move |id, _, _| on.call(id));
    }
    if let Some(on) = props.handler("onOpen") {
        row = row.on_open(move |id, _, _| on.call(id));
    }
    row.into_any_element()
}
