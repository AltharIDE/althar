//! `setup/RepositoryFiles`: `<RepositoryFiles value onChange error? text? />`, and its stories' `Kept`, which keeps
//! what was switched as a consumer does, and `Settings`, the same in a project's settings under its button.

use althar_kit::{
    foundations::IconName,
    primitives::{Button, ButtonSize, ButtonVariant},
};
use althar_kit_setup::{
    control_center::{
        ControlCenter, ControlDetail, ControlGrid, ControlModule, ControlPart, ControlWords,
    },
    repository_files::{RepositoryFiles, RepositoryFilesProps, repository_files_words},
};
use althar_words::types::RepositoryFilesTextSummaryArg0;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/RepositoryFiles/RepositoryFiles.tsx";
const STORIES: &str = "src/setup/RepositoryFiles/RepositoryFiles.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "RepositoryFiles", repository_files);
    registry.local(STORIES, "Kept", kept);
    registry.local(STORIES, "Settings", settings);
}

/// `Settings`: every setting, or the files' own page, whichever is open; what is switched is kept, and the module
/// says it.
fn settings(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let sub = |part: &'static str| gpui_kit::ElementId::from((id.clone(), part));
    let given = props.de::<RepositoryFilesProps>().value;
    let value = window.use_keyed_state(sub("value"), cx, |_, _| given);
    let files = window.use_keyed_state(sub("files"), cx, |_, _| false);
    let now = *value.read(cx);
    let trigger = Button::new(sub("trigger"), "Settings")
        .size(ButtonSize::Small)
        .variant(ButtonVariant::Quiet)
        .icon(IconName::Gear);
    let center = ControlCenter::new(sub("center"), trigger)
        .default_open(true)
        .label("Kestrel’s settings");
    let title = "Repository files";
    let to = files.clone();
    let shows = move |open: bool| {
        let to = to.clone();
        move |window: &mut Window, cx: &mut App| {
            to.update(cx, |files, _| *files = open);
            window.refresh();
        }
    };
    let page = match *files.read(cx) {
        false => {
            let summary = repository_files_words(None).summary(&RepositoryFilesTextSummaryArg0 {
                write_skills: now.write_skills,
                write_open_spec: now.write_open_spec,
                push_protected: now.push_protected,
            });
            let open = shows(true);
            let module = ControlModule::new(sub("module"), title)
                .name(format!("{title} {summary}"))
                .on_click(move |_, window, cx| open(window, cx))
                .child(ControlWords::new(summary));
            ControlGrid::new().child(module).into_any_element()
        }
        true => {
            let back = shows(false);
            let switches = RepositoryFiles::new(sub("switches"), now).on_change(
                move |file, on, window, cx| {
                    value.update(cx, |value, _| *value = value.with(file, on));
                    window.refresh();
                },
            );
            ControlDetail::new(sub("detail"), title)
                .on_back(move |_, window, cx| back(window, cx))
                .child(ControlPart::sheet().child(switches))
                .into_any_element()
        }
    };
    center.child(page).into_any_element()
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
