//! `thread/Canvas/SaveToRepo`: `<SaveToRepo title name version repositories place first rule saved folders
//! onRepository onSave onStop onSettings />`.

use althar_kit_thread::save_to_repo::{SaveToRepo, SaveToRepoProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Canvas/SaveToRepo.tsx",
        "SaveToRepo",
        save_to_repo,
    );
}

fn save_to_repo(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut save = SaveToRepo::new(props.id(), props.de::<SaveToRepoProps>());
    if let Some(repository) = props.handler("onRepository") {
        save = save.on_repository(move |id, _, _| repository.call(id));
    }
    if let Some(on) = props.handler("onSave") {
        save = save.on_save(move |to, _, _| {
            on.call(serde_json::json!({
                "repositoryId": to.repository_id.as_ref(),
                "path": to.path.as_ref(),
                "makeHome": to.make_home,
            }))
        });
    }
    if let Some(stop) = props.handler("onStop") {
        save = save.on_stop(move |_, _| stop.call(()));
    }
    if let Some(settings) = props.handler("onSettings") {
        save = save.on_settings(move |_, _| settings.call(()));
    }
    save.into_any_element()
}
