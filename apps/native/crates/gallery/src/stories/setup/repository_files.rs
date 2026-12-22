//! `setup/RepositoryFiles`: `<RepositoryFiles value onChange error? text? />`, and its stories' `Kept`, which keeps
//! what was switched as a consumer does.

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
use althar_words::args::RepositoryFilesTextSummaryArg0;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/RepositoryFiles/RepositoryFiles.tsx";
const STORIES: &str = "src/setup/RepositoryFiles/RepositoryFiles.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "RepositoryFiles", repository_files);
    registry.local(STORIES, "Kept", kept);
    registry.local(STORIES, "Settings", settings);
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

/// `Settings`: the project's settings under their button, the module saying where the permissions stand and opening
/// out to them; what is open and what is switched are kept here, as its `useState` does.
fn settings(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let files = props.de::<RepositoryFilesProps>();
    let open = window.use_keyed_state((id.clone(), "open"), cx, |_, _| false);
    let value = window.use_keyed_state((id.clone(), "value"), cx, |_, _| files.value);
    let now = *value.read(cx);
    let turn = |to: bool| {
        let open = open.clone();
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            open.update(cx, |open, cx| {
                *open = to;
                cx.notify();
            })
        }
    };
    let title = "Repository files";
    let center = ControlCenter::new(
        id.clone(),
        Button::new((id.clone(), "trigger"), "Settings")
            .size(ButtonSize::Small)
            .variant(ButtonVariant::Quiet)
            .icon(IconName::Gear),
    )
    .label("Kestrel’s settings")
    .default_open(true);
    if !*open.read(cx) {
        let summary = repository_files_words(None).summary(&RepositoryFilesTextSummaryArg0 {
            write_skills: now.write_skills,
            write_open_spec: now.write_open_spec,
            push_protected: now.push_protected,
        });
        return center
            .child(
                ControlGrid::new().child(
                    ControlModule::new((id.clone(), "files"), title)
                        .name(format!("Repository files {summary}"))
                        .on_click(turn(true))
                        .child(ControlWords::new(summary.clone())),
                ),
            )
            .into_any_element();
    }
    center
        .child(
            ControlDetail::new((id.clone(), "detail"), title)
                .on_back(turn(false))
                .child(
                    ControlPart::sheet().child(
                        RepositoryFiles::new((id.clone(), "files"), now)
                            .props(files)
                            .on_change(move |file, on, _, cx| {
                                value.update(cx, |value, cx| {
                                    *value = value.with(file, on);
                                    cx.notify();
                                })
                            }),
                    ),
                ),
        )
        .into_any_element()
}
