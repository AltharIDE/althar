//! `setup/Runnables`: `<Runnables project runnables … />`, `<RunnableList … />`, `<AddRunnable way repositories scripts
//! … />` and `<EditRunnable name command own from repository repositories … />`, and `RunningPage.stories`' own
//! `Page`, a project's Settings › Running.

use althar_kit_setup::runnables::{
    AddRunnable, AddRunnableProps, EditRunnable, EditRunnableProps, RunnableList,
    RunnableListProps, Runnables,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};
use serde_json::json;

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/Runnables/Runnables.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "RunnableList", |props, _, _| {
        list(props).into_any_element()
    });
    registry.component(MODULE, "Runnables", runnables);
    registry.component(MODULE, "AddRunnable", add);
    registry.component(MODULE, "EditRunnable", edit);
}

/// The list with the story's handlers.
fn list(props: &Props) -> RunnableList {
    let mut list = RunnableList::new(props.id(), props.de::<RunnableListProps>());
    if let Some(on) = props.handler("onOrder") {
        list = list.on_order(move |ids, _, _| {
            on.call([ids.iter().map(|id| id.to_string()).collect::<Vec<_>>()])
        });
    }
    if let Some(on) = props.handler("onDefault") {
        list = list.on_default(move |id, _, _| on.call([id.to_string()]));
    }
    if let Some(on) = props.handler("onEdit") {
        list = list.on_edit(move |id, _, _| on.call([id.to_string()]));
    }
    if let Some(on) = props.handler("onRemove") {
        list = list.on_remove(move |id, _, _| on.call([id.to_string()]));
    }
    list
}

fn runnables(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut dialog = Runnables::new(
        props.id(),
        props.str("project").unwrap_or_default().to_string(),
        list(props),
    );
    if let Some(on) = props.handler("onAdd") {
        dialog = dialog.on_add(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClose") {
        dialog = dialog.on_close(move |_, _| on.call(()));
    }
    dialog.into_any_element()
}

fn add(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut dialog = AddRunnable::new(props.id(), props.de::<AddRunnableProps>());
    if let Some(on) = props.handler("onAdd") {
        dialog = dialog.on_add(move |typed, _, _| {
            on.call([json!({
                "name": typed.name,
                "command": typed.command,
                "repository": typed.repository,
            })])
        });
    }
    if let Some(on) = props.handler("onAddScripts") {
        dialog = dialog.on_add_scripts(move |ids, _, _| {
            on.call([ids.iter().map(|id| id.to_string()).collect::<Vec<_>>()])
        });
    }
    if let Some(on) = props.handler("onAsk") {
        dialog = dialog.on_ask(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClose") {
        dialog = dialog.on_close(move |_, _| on.call(()));
    }
    dialog.into_any_element()
}

fn edit(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut dialog = EditRunnable::new(props.id(), props.de::<EditRunnableProps>());
    if let Some(on) = props.handler("onSave") {
        dialog = dialog.on_save(move |changed, _, _| {
            on.call([json!({
                "name": changed.name,
                "command": changed.command,
                "repository": changed.repository,
            })])
        });
    }
    if let Some(on) = props.handler("onRemove") {
        dialog = dialog.on_remove(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClose") {
        dialog = dialog.on_close(move |_, _| on.call(()));
    }
    dialog.into_any_element()
}
