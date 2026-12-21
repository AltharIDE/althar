//! `setup/TaskPreviews`: `<DiffersLine projects onUseEverywhere? busy? error? />`, `<PlanPreview countdown sample />`,
//! `<RoundsPreview rounds out facts />`, `<PullRequestPreview end screenshots issues seal sample />`,
//! `<PullRequestCard label title number state?>{children}</PullRequestCard>` and `<SettingPreviews>`.

use althar_kit::foundations::{Icon, IconName};
use althar_kit_setup::task_previews::{
    DiffersLine, DiffersLineProps, PlanPreview, PlanPreviewProps, PullRequestCard,
    PullRequestPreview, PullRequestPreviewProps, RoundsPreview, RoundsPreviewProps,
    SettingPreviews,
};
use althar_kit_setup::{SettingList, SettingSwitch};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};
use std::rc::Rc;

use crate::tree::{Props, Registry};

/// `InRow`: the line as it sits, the note of a setting's row, which describes the row's switch by all it says.
fn in_row(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut line = DiffersLine::new(props.id(), props.de::<DiffersLineProps>());
    if let Some(on) = props.handler("onUseEverywhere") {
        line = line.on_use_everywhere(on.listener());
    }
    let said = line.said();
    SettingList::new()
        .rows(
            SettingSwitch::build(
                (props.id(), "row"),
                "Post screenshots to pull requests automatically",
                false,
                false,
                Some(Rc::new(|_: bool, _: &mut Window, _: &mut App| {}) as _),
            )
            .glyph(Icon::new(IconName::Image).size(15.))
            .note(line.into_any_element())
            .described(said),
        )
        .into_any_element()
}

pub fn register(registry: &mut Registry) {
    registry.local(
        "src/setup/TaskPreviews/DiffersLine.stories.tsx",
        "InRow",
        in_row,
    );
    registry.component(
        "src/setup/TaskPreviews/DiffersLine.tsx",
        "DiffersLine",
        |props, _, _| {
            let mut line = DiffersLine::new(props.id(), props.de::<DiffersLineProps>());
            if let Some(on) = props.handler("onUseEverywhere") {
                line = line.on_use_everywhere(on.listener());
            }
            line.into_any_element()
        },
    );
    registry.component(
        "src/setup/TaskPreviews/PlanPreview.tsx",
        "PlanPreview",
        |props, _, _| {
            PlanPreview::new(props.id(), props.de::<PlanPreviewProps>()).into_any_element()
        },
    );
    registry.component(
        "src/setup/TaskPreviews/RoundsPreview.tsx",
        "RoundsPreview",
        |props, _, _| {
            RoundsPreview::new(props.id(), props.de::<RoundsPreviewProps>()).into_any_element()
        },
    );
    registry.component(
        "src/setup/TaskPreviews/PullRequestPreview.tsx",
        "PullRequestPreview",
        |props, _, _| {
            PullRequestPreview::new(props.id(), props.de::<PullRequestPreviewProps>())
                .into_any_element()
        },
    );
    registry.component(
        "src/setup/TaskPreviews/PullRequestCard.tsx",
        "PullRequestCard",
        |props, _, _| {
            let mut card = PullRequestCard::new(
                props.id(),
                props.text("label"),
                props.text("title"),
                props.text("number"),
            );
            if let Some(state) = props.node("state") {
                card = card.state(state);
            }
            card.children(props.children()).into_any_element()
        },
    );
    registry.component(
        "src/setup/TaskPreviews/SettingPreviews.tsx",
        "SettingPreviews",
        |props, _, _| {
            SettingPreviews::new()
                .children(props.children())
                .into_any_element()
        },
    );
}
