//! `setup/RepositoryFiles`: `<RepositoryFiles value onChange error? text? />`, and its stories' `Kept`, which keeps
//! what was switched as a consumer does.

use althar_kit_setup::repository_files::{RepositoryFiles, RepositoryFilesProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/RepositoryFiles/RepositoryFiles.tsx";
const STORIES: &str = "src/setup/RepositoryFiles/RepositoryFiles.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "RepositoryFiles", repository_files);
    registry.local(STORIES, "Kept", kept);
}

fn repository_files(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let files = props.de::<RepositoryFilesProps>();
    let mut files = RepositoryFiles::new(props.id(), files.value).props(files);
    if let Some(on_change) = props.handler("onChange") {
        files = files.on_change(move |file, on, _, _| on_change.call((file.as_str(), on)));
    }
    files.into_any_element()
}

/// `Kept`: one switched shows at once, and the story hears of it.
fn kept(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let files = props.de::<RepositoryFilesProps>();
    let value = window.use_keyed_state((props.id(), "kept"), cx, |_, _| files.value);
    let now = *value.read(cx);
    let on_change = props.handler("onChange");
    RepositoryFiles::new(props.id(), now)
        .props(RepositoryFilesProps {
            value: now,
            ..files
        })
        .on_change(move |file, on, _, cx| {
            value.update(cx, |value, cx| {
                *value = value.with(file, on);
                cx.notify();
            });
            if let Some(on_change) = &on_change {
                on_change.call((file.as_str(), on));
            }
        })
        .into_any_element()
}
